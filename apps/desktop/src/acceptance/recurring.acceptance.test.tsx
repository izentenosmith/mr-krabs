// REQ-52 (pages/recurring.md, pages/dashboard.md "Próximos" @ D0 9fb334a): Recurrentes — rules,
// editor (incl. transfer, DEC-108), detection, since last run with post/link/skip — the launch
// banner and Resumen's "Próximos", through the whole App against a mocked `api`. Amounts are
// Rust's `display` text: fixtures make `minor` disagree so the UI must show `display` verbatim.
import { cleanup, act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import {
  ApiError,
  type MoneyDto,
  type OccurrenceDto,
  type RecurringRuleDto,
  type RecurringSuggestionDto,
  type TxRowDto,
  type UpcomingDto,
} from "@mr-krabs/api-client";

import { launchBanner } from "@/features/recurring/bannerState";
import i18n from "@/i18n";
import { chooseLanguage, loadLanguagePreference } from "@/i18n/language";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";
import { inEnglish } from "@/test/inEnglish";
import { percent } from "@/test/percent";

import { account, renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  card: { summary: vi.fn() },
  category: { tree: vi.fn() },
  report: { cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn() },
  recurring: {
    list: vi.fn(),
    upsert: vi.fn(),
    delete: vi.fn(),
    post: vi.fn(),
    skip: vi.fn(),
    link: vi.fn(),
    candidates: vi.fn(),
    sinceLastRun: vi.fn(),
    detect: vi.fn(),
    dismiss: vi.fn(),
  },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const toastSpy = vi.hoisted(() => ({ error: vi.fn(), plain: vi.fn() }));
vi.mock("sonner", async (importOriginal) => {
  const actual = await importOriginal<typeof import("sonner")>();
  const toast = Object.assign((...a: unknown[]) => toastSpy.plain(...a), actual.toast, { error: toastSpy.error });
  return { ...actual, toast };
});

const money = (display: string): MoneyDto => ({ minor: "1", currency: "CLP", display });
const NA = () => new ApiError("NOT_IMPLEMENTED", "stub");

const checking = account("acc-1", "Cuenta corriente", "checking", "$1.000.000");
const savings = account("acc-2", "Ahorro", "savings", "$5.000.000");

const tree = (kind: "expense" | "income") =>
  kind === "expense"
    ? [
        { id: "cat-house", name: "Vivienda", kind, parentId: null, sortOrder: 0, isArchived: false, isSystem: false, children: [] },
        { id: "cat-util", name: "Servicios básicos", kind, parentId: null, sortOrder: 1, isArchived: false, isSystem: false, children: [] },
      ]
    : [{ id: "cat-salary", name: "Sueldo", kind, parentId: null, sortOrder: 0, isArchived: false, isSystem: false, children: [] }];

function rule(over: Partial<RecurringRuleDto> = {}): RecurringRuleDto {
  return {
    id: "r-rent",
    name: "Arriendo",
    kind: "bill",
    template: { type: "expense", accountId: "acc-1", accountName: "Cuenta corriente", categoryId: "cat-house", categoryName: "Vivienda" },
    recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
    nextDate: "2026-11-05",
    windowDays: 0,
    amount: { mode: "exact", amount: money("$650.000") },
    currency: "CLP",
    description: "Arriendo",
    lastPaid: null,
    split: null,
    ...over,
  };
}

const light = rule({
  id: "r-light",
  name: "Luz",
  template: { type: "expense", accountId: "acc-1", accountName: "Cuenta corriente", categoryId: "cat-util", categoryName: "Servicios básicos" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 12 },
  nextDate: "2026-12-12",
  windowDays: 3,
  amount: { mode: "range", min: money("$35.000"), max: money("$60.000") },
  lastPaid: { date: "2026-11-12", entryId: "tx-9", amount: money("$72.400"), flag: "out_of_range" },
});
const salary = rule({
  id: "r-pay",
  name: "Sueldo",
  kind: "income",
  template: { type: "income", accountId: "acc-1", accountName: "Cuenta corriente", categoryId: "cat-salary", categoryName: "Sueldo" },
  recurrence: { freq: "monthly", interval: 1, monthDay: -1 },
  nextDate: "2026-12-31",
  windowDays: 5,
  amount: { mode: "approximate", amount: money("$3.000.000"), tolerancePct: 5, tolerance: percent(500, "5,0 %") },
});
const toSavings = rule({
  id: "r-save",
  name: "Ahorro mensual",
  kind: "transfer",
  template: { type: "transfer", fromAccountId: "acc-1", fromAccountName: "Cuenta corriente", toAccountId: "acc-2", toAccountName: "Ahorro" },
  recurrence: { freq: "yearly", interval: 2, monthDay: 3 },
  nextDate: "2027-03-03",
});

function occ(r: RecurringRuleDto, date: string, over: Partial<OccurrenceDto> = {}): OccurrenceDto {
  return {
    ruleId: r.id,
    ruleName: r.name,
    kind: r.kind,
    date,
    windowEnd: date,
    currency: "CLP",
    expected: r.amount,
    overdue: false,
    actionable: true,
    ruleNextDate: date,
    ...over,
  };
}

const suggestion = (key: string, description: string): RecurringSuggestionDto => ({
  key,
  kind: "subscription",
  accountId: "acc-1",
  accountName: "Cuenta corriente",
  categoryId: "cat-util",
  categoryName: "Servicios básicos",
  toAccountId: null,
  toAccountName: null,
  description,
  recurrence: { freq: "monthly", interval: 1, monthDay: 3 },
  startDate: "2026-12-03",
  windowDays: 0,
  amount: { mode: "exact", amount: money("$5.990") },
  count: 8,
  lastDate: "2026-11-03",
});

const candidate: TxRowDto = {
  id: "tx-enel",
  date: "2026-11-13",
  kind: "expense",
  description: "ENEL PAGO EN LINEA",
  accountId: "acc-1",
  accountName: "Cuenta corriente",
  categoryId: "cat-util",
  categoryName: "Servicios básicos",
  counterAccountId: null,
  counterAccountName: null,
  amount: money("-$58.200"),
  status: "cleared",
  installments: null,
  payerMemberId: null,
  attributedMemberId: null,
  isShared: false,
  myShare: null,
  isSettlement: false,
};

/** A small stateful fake of R1: rules and pending occurrences. */
/** `report_upcoming` answering the next occurrence of each rule, in order. */
const upItems = (...rs: RecurringRuleDto[]): UpcomingDto => ({
  excluded: [],
  converted: [],
  items: rs.map((r) => ({ type: "occurrence" as const, ...occ(r, r.nextDate) })),
});

let rules: RecurringRuleDto[];
let pending: OccurrenceDto[];

beforeEach(() => {
  launchBanner.reset();
  rules = [rule(), light, salary];
  pending = [occ(rule(), "2026-11-05", { overdue: true }), occ(light, "2026-12-12", { windowEnd: "2026-12-15" })];
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([checking, savings]);
  api.category.tree.mockImplementation(({ kind }: { kind: "expense" | "income" }) => Promise.resolve(tree(kind)));
  api.recurring.list.mockImplementation(() => Promise.resolve([...rules]));
  api.recurring.sinceLastRun.mockImplementation(() => Promise.resolve([...pending]));
  api.recurring.candidates.mockResolvedValue([]);
  api.recurring.detect.mockResolvedValue([]);
  api.recurring.upsert.mockImplementation((input: { name: string }) => {
    const created = rule({ id: "r-new", name: input.name });
    rules = [...rules, created];
    return Promise.resolve(created);
  });
  const clear = ({ ruleId, occurrenceDate }: { ruleId: string; occurrenceDate: string }) => {
    pending = pending.filter((o) => !(o.ruleId === ruleId && o.date === occurrenceDate));
    return Promise.resolve({});
  };
  api.recurring.post.mockImplementation(clear);
  api.recurring.link.mockImplementation(clear);
  api.recurring.skip.mockImplementation(clear);
  api.recurring.dismiss.mockResolvedValue(null);
  api.recurring.delete.mockImplementation((id: string) => {
    rules = rules.filter((r) => r.id !== id);
    return Promise.resolve(null);
  });
  api.report.cashFlow.mockRejectedValue(NA());
  api.report.spending.mockRejectedValue(NA());
  api.report.upcoming.mockRejectedValue(NA());
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => vi.clearAllMocks());

const page = async () => {
  renderApp("/recurring");
  return screen.findByRole("heading", { level: 1, name: "Recurrentes" });
};
/** The pointer over `el` shows `hint` in the app's tooltip, never the system's. */
async function explains(el: HTMLElement, hint: string) {
  expect(el.closest("[title]")).toBeNull();
  fireEvent.mouseOver(el);
  expect(await screen.findByRole("tooltip")).toHaveTextContent(hint);
  fireEvent.mouseLeave(el.closest("[data-cut-row]")!);
  await waitFor(() => expect(screen.queryByRole("tooltip")).not.toBeInTheDocument());
}
const rulesCard = () => screen.getByRole("region", { name: "Reglas" });
const sinceCard = () => screen.getByRole("region", { name: "Desde la última vez" });

describe("Recurrentes: rules (AC1, AC2)", () => {
  it("is in the sidebar and lists each rule with Rust's text only", async () => {
    await page();
    expect(screen.getByRole("link", { name: "Recurrentes" })).toBeInTheDocument();
    const card = rulesCard();
    await within(card).findByRole("button", { name: "Editar Arriendo" });
    // Frequency from structured fields; window " (+n)"; amounts verbatim.
    expect(within(card).getByText("Mensual, día 5")).toBeInTheDocument();
    expect(within(card).getByText("Mensual, día 12")).toBeInTheDocument();
    await explains(within(card).getByText("(+3)", { exact: false }), "Puede llegar hasta 3 días después");
    expect(within(card).getByText("Mensual, último día")).toBeInTheDocument();
    expect(within(card).getByText("$650.000")).toBeInTheDocument();
    expect(within(card).getByText("$35.000 – $60.000")).toBeInTheDocument();
    expect(within(card).getByText("≈ $3.000.000 ± 5,0 %")).toBeInTheDocument();
    expect(within(card).getByText("Gasto fijo · Cuenta corriente · Servicios básicos")).toBeInTheDocument();
    // X-907: the tolerance follows the active language.
    await inEnglish(() => expect(within(card).getByText("≈ $3.000.000 ± 5.0%")).toBeInTheDocument());
    // FR-BU-06: the last paid amount outside the range is flagged, with what was expected.
    const flagged = within(card).getByText("Fuera de rango").parentElement!;
    expect(flagged).toHaveTextContent("$72.400");
    await explains(flagged, "Esperado: $35.000 – $60.000");
  });

  it("shows a transfer rule's accounts and a yearly frequency (DEC-108)", async () => {
    rules = [toSavings];
    await page();
    const card = rulesCard();
    expect(await within(card).findByText("Transferencia · Cuenta corriente → Ahorro")).toBeInTheDocument();
    expect(within(card).getByText("Cada 2 años, 3 de marzo")).toBeInTheDocument();
  });

  it("empty: the Inbox line; not available: Hourglass and Nueva regla disabled", async () => {
    rules = [];
    const view = await page();
    expect(await within(rulesCard()).findByText(/Aún no hay reglas/)).toBeInTheDocument();
    view.ownerDocument.body.innerHTML = "";
    api.recurring.list.mockRejectedValue(NA());
    await page();
    await waitFor(() => expect(within(rulesCard()).getByText("Aún no disponible")).toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Nueva regla" })).toBeDisabled();
  });
});

describe("REQ-52 step 1: create a rule, post an occurrence from since last run", () => {
  it("creates a rule with the editor's fields as text, and focus lands on its name", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva regla" }));
    const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Agua" } });
    await within(dialog).findByRole("option", { name: "Servicios básicos" });
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "acc-1" } });
    fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-util" } });
    fireEvent.change(within(dialog).getByLabelText("Día"), { target: { value: "-1" } });
    fireEvent.change(within(dialog).getByLabelText("Próxima fecha"), { target: { value: "2026-12-31" } });
    fireEvent.click(within(dialog).getByLabelText("Aproximado"));
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "18.500" } });
    fireEvent.change(within(dialog).getByLabelText("Tolerancia"), { target: { value: "10" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.recurring.upsert).toHaveBeenCalledWith({
      name: "Agua",
      kind: "bill",
      template: { type: "expense", accountId: "acc-1", categoryId: "cat-util" },
      recurrence: { freq: "monthly", interval: 1, monthDay: -1 },
      startDate: "2026-12-31",
      windowDays: 0,
      amount: { mode: "approximate", amount: { amount: "18.500", currency: "CLP" }, tolerancePct: 10 },
      description: null,
    });
    // DEC-112: after the refetch, focus is on the created rule's name button.
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Agua" })).toHaveFocus());
  });

  it("posts the oldest occurrence with the confirmed amount; the row leaves and focus moves on", async () => {
    await page();
    const card = sinceCard();
    await within(card).findByText("Arriendo · Gasto fijo");
    expect(within(card).getByText("Atrasado")).toBeInTheDocument();
    expect(within(card).getAllByText("Cuenta corriente · Vivienda")).toHaveLength(1);
    fireEvent.click(within(card).getAllByRole("button", { name: /^Registrar / })[0]!);
    const dialog = await screen.findByRole("dialog", { name: "Registrar Arriendo · 5 nov" });
    // Amount prefilled from Rust's display; date from the occurrence; account text from the rule.
    expect(within(dialog).getByLabelText("Monto")).toHaveValue("$650.000");
    expect(within(dialog).getByLabelText("Fecha")).toHaveValue("2026-11-05");
    expect(within(dialog).getByText("Cuenta corriente · Vivienda — de la regla")).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "655.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.recurring.post).toHaveBeenCalledWith({
      ruleId: "r-rent",
      occurrenceDate: "2026-11-05",
      amount: { amount: "655.000", currency: "CLP" },
      date: "2026-11-05",
    });
    await waitFor(() => expect(within(card).queryByText("Arriendo · Gasto fijo")).not.toBeInTheDocument());
    // The since-last-run target: the next actionable row's Registrar.
    await waitFor(() => expect(within(card).getByRole("button", { name: /^Registrar / })).toHaveFocus());
  });

  it("a range rule's amount starts empty; a candidate links instead of posting", async () => {
    api.recurring.candidates.mockResolvedValue([candidate]);
    await page();
    const card = sinceCard();
    await within(card).findByText("Luz · Gasto fijo");
    fireEvent.click(within(card).getAllByRole("button", { name: /^Registrar / })[1]!);
    const dialog = await screen.findByRole("dialog", { name: "Registrar Luz · 12 dic" });
    expect(within(dialog).getByLabelText("Monto")).toHaveValue("");
    const pick = await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200");
    fireEvent.click(pick);
    expect(within(dialog).queryByLabelText("Monto")).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Vincular" }));
    await waitFor(() => expect(api.recurring.link).toHaveBeenCalledWith({ ruleId: "r-light", occurrenceDate: "2026-12-12", entryId: "tx-enel" }));
    expect(api.recurring.post).not.toHaveBeenCalled();
  });

  it("a Vincular VALIDATION says 'ya está vinculado' even when the refetch drops that candidate (a940d86)", async () => {
    api.recurring.candidates.mockResolvedValueOnce([candidate]).mockResolvedValue([]);
    // R1 (#62): "already linked" is the field code on `entryId`.
    api.recurring.link.mockRejectedValueOnce(new ApiError("VALIDATION", "linked", { entryId: "errors.field.alreadyLinked" }));
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[1]!);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Vincular" }));
    expect(await within(dialog).findByText("Ese movimiento ya está vinculado. Elige otro.")).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Registrar" })).toBeInTheDocument());
    expect(within(dialog).queryByText("Ese movimiento ya no está disponible.")).not.toBeInTheDocument();
  });

  it("NOT_FOUND refetches the list before the dialog closes (a940d86)", async () => {
    await page();
    const before = api.recurring.sinceLastRun.mock.calls.length;
    api.recurring.post.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[0]!);
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.recurring.sinceLastRun.mock.calls.length).toBeGreaterThan(before);
  });

  it("a one-day window says '1 día' (DEC-115 copy)", async () => {
    rules = [{ ...light, windowDays: 1 }];
    await page();
    await explains(await within(rulesCard()).findByText("(+1)", { exact: false }), "Puede llegar hasta 1 día después");
  });

  it("candidates that fail leave posting usable", async () => {
    api.recurring.candidates.mockRejectedValue(NA());
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("No pudimos buscar movimientos ya registrados.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Registrar" })).toBeEnabled();
  });

  it("NOT_FOUND (posted elsewhere) closes with a toast; a field VALIDATION stays under Monto", async () => {
    await page();
    const card = sinceCard();
    api.recurring.post.mockRejectedValueOnce(new ApiError("VALIDATION", "bad", { amount: "errors.field.invalidAmount" }));
    fireEvent.click((await within(card).findAllByRole("button", { name: /^Registrar / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(await within(dialog).findByText("Monto no válido")).toBeInTheDocument();
    api.recurring.post.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.error).toHaveBeenCalledWith("Esta fecha ya no está pendiente.");
  });

  it("Omitir asks first (Cancelar focused) and skips", async () => {
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    const dialog = await screen.findByRole("dialog", { name: "¿Omitir Arriendo del 5 nov?" });
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveFocus());
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(api.recurring.skip).toHaveBeenCalledWith({ ruleId: "r-rent", occurrenceDate: "2026-11-05" }));
    await waitFor(() => expect(within(sinceCard()).queryByText("Arriendo · Gasto fijo")).not.toBeInTheDocument());
  });

  it("a rule's later occurrence waits for the oldest (Rust's actionable mark)", async () => {
    pending = [occ(light, "2026-11-12"), occ(light, "2026-12-12", { actionable: false, ruleNextDate: "2026-11-12" })];
    await page();
    const card = sinceCard();
    expect(await within(card).findByText("Primero registra u omite el 12 nov.")).toBeInTheDocument();
    expect(within(card).getAllByRole("button", { name: /^Registrar / })).toHaveLength(1);
  });

  it("all clear", async () => {
    pending = [];
    await page();
    expect(await within(sinceCard()).findByText(/Todo al día/)).toBeInTheDocument();
  });
});

describe("REQ-52 step 2: dismiss a detection suggestion (AC8)", () => {
  it("Buscar patrones shows suggestions; Descartar removes one; Crear regla prefills the editor", async () => {
    api.recurring.detect.mockResolvedValue([suggestion("s-1", "SPOTIFY"), suggestion("s-2", "NETFLIX")]);
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    const card = await screen.findByRole("region", { name: "Sugerencias" });
    expect(api.recurring.detect).toHaveBeenCalledWith({});
    expect(within(card).getByText("SPOTIFY")).toBeInTheDocument();
    expect(within(card).getAllByText("8 movimientos")).toHaveLength(2);
    fireEvent.click(within(card).getAllByRole("button", { name: /^Descartar / })[0]!);
    await waitFor(() => expect(within(card).queryByText("SPOTIFY")).not.toBeInTheDocument());
    expect(api.recurring.dismiss).toHaveBeenCalledWith({ key: "s-1" });
    await waitFor(() => expect(within(card).getByRole("button", { name: /^Crear regla / })).toHaveFocus());

    fireEvent.click(within(card).getByRole("button", { name: /^Crear regla / }));
    const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
    expect(within(dialog).getByLabelText("Nombre")).toHaveValue("NETFLIX");
    expect(within(dialog).getByLabelText("Tipo")).toHaveValue("subscription");
    expect(within(dialog).getByLabelText("Monto")).toHaveValue("$5.990");
    expect(within(dialog).getByLabelText("Próxima fecha")).toHaveValue("2026-12-03");
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(within(card).getByText("No quedan sugerencias por revisar.")).toBeInTheDocument());
    // a940d86 / DEC-112: a rule created from a suggestion takes focus in Reglas.
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar NETFLIX" })).toHaveFocus());
  });

  it("not available: a toast, no card; an empty answer says so", async () => {
    api.recurring.detect.mockRejectedValueOnce(NA());
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    await waitFor(() => expect(toastSpy.plain).toHaveBeenCalledWith("Aún no disponible", expect.anything()));
    expect(screen.queryByRole("region", { name: "Sugerencias" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    expect(await screen.findByText("No encontramos patrones nuevos en los últimos 12 meses.")).toBeInTheDocument();
  });
});

describe("editor details (AC3, AC4)", () => {
  it("a transfer rule takes Desde and Hacia; switching kind clears a category of the other picker", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva regla" }));
    const dialog = await screen.findByRole("dialog");
    await within(dialog).findByRole("option", { name: "Vivienda" });
    fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-house" } });
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "subscription" } });
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("cat-house");
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "transfer" } });
    expect(within(dialog).getByLabelText("Desde")).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "income" } });
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("");

    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "transfer" } });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Ahorro" } });
    fireEvent.change(within(dialog).getByLabelText("Desde"), { target: { value: "acc-1" } });
    fireEvent.change(within(dialog).getByLabelText("Hacia"), { target: { value: "acc-2" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "100.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.recurring.upsert).toHaveBeenCalledWith(
        expect.objectContaining({
          kind: "transfer",
          template: { type: "transfer", fromAccountId: "acc-1", toAccountId: "acc-2" },
          amount: { mode: "exact", amount: { amount: "100.000", currency: "CLP" } },
        }),
      ),
    );
  });

  it("edit prefills from display and tolerancePct; Rust's field errors land under their fields", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Sueldo" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    expect(within(dialog).getByLabelText("Monto")).toHaveValue("$3.000.000");
    expect(within(dialog).getByLabelText("Tolerancia")).toHaveValue("5");
    expect(within(dialog).getByLabelText("Día")).toHaveValue("-1");
    api.recurring.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { windowDays: "errors.field.outOfRange" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Está fuera del rango permitido")).toBeInTheDocument();
    expect(api.recurring.upsert).toHaveBeenCalledWith(expect.objectContaining({ id: "r-pay" }), expect.objectContaining({ id: "r-pay" }));
  });

  it.each([
    [{ kind: "errors.field.mismatch" }, "No corresponde a los campos elegidos; elige otro tipo"],
    [{ startDate: "errors.field.noLaterOccurrence" }, "La regla no tiene más fechas; revisa la próxima fecha y la frecuencia"],
  ])("DEC-127: the editor shows %o under its field with its own copy", async (fields, text) => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Sueldo" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    api.recurring.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", fields));
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText(text)).toBeInTheDocument();
    expect(within(dialog).queryByText("Revisa los datos ingresados.")).not.toBeInTheDocument();
  });

  it("deletes from the row menu; focus goes to the next rule's name", async () => {
    await page();
    const trigger = await within(rulesCard()).findByRole("button", { name: "Más acciones para Arriendo" });
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
    const dialog = await screen.findByRole("dialog", { name: "Eliminar «Arriendo»" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.recurring.delete).toHaveBeenCalledWith("r-rent"));
    expect(toastSpy.plain).toHaveBeenCalledWith("Regla eliminada");
    await waitFor(() => expect(screen.getByRole("button", { name: "Editar Luz" })).toHaveFocus());
  });
});

describe("launch banner (AC9)", () => {
  it("shows once per launch on other pages; Revisar goes to Recurrentes and hides it", async () => {
    renderApp("/");
    await screen.findByText("Tienes 2 movimientos recurrentes pendientes desde la última vez.", { selector: "p" });
    // Announced once through a visually hidden status region.
    await waitFor(() =>
      expect(screen.getAllByRole("status").some((s) => s.textContent === "Tienes 2 movimientos recurrentes pendientes desde la última vez.")).toBe(true),
    );
    fireEvent.click(screen.getByRole("link", { name: "Revisar" }));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Recurrentes" })).toHaveFocus());
    expect(screen.queryByText(/pendientes desde la última vez/, { selector: "p" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("link", { name: "Resumen" }));
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    expect(screen.queryByText(/pendientes desde la última vez/, { selector: "p" })).not.toBeInTheDocument();
  });

  it("singular text; Ocultar aviso hides it and focuses the page title", async () => {
    pending = [occ(rule(), "2026-11-05")];
    renderApp("/");
    await screen.findByText("Tienes 1 movimiento recurrente pendiente desde la última vez.", { selector: "p" });
    fireEvent.click(screen.getByRole("button", { name: "Ocultar aviso" }));
    expect(screen.queryByText(/pendiente desde la última vez/, { selector: "p" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus();
  });

  it("never shows for NOT_IMPLEMENTED or an error", async () => {
    api.recurring.sinceLastRun.mockRejectedValue(NA());
    renderApp("/");
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    await act(async () => {});
    expect(screen.queryByRole("link", { name: "Revisar" })).not.toBeInTheDocument();
  });
});

describe("Resumen 'Próximos' (AC10)", () => {
  const upcoming = (n: number): UpcomingDto => ({
    excluded: [],
    converted: [],
    items: [
      { type: "occurrence", ...occ(rule(), "2026-11-05", { overdue: true }) },
      { type: "occurrence", ...occ(salary, "2026-12-20", { windowEnd: "2026-12-25" }) },
      { type: "card_due", date: "2026-12-15", accountId: "card-1", accountName: "Visa Banco", cardId: "card-1", billed: money("$500.000"), leftToPay: money("$412.300"), overdue: false },
      {
        type: "installment",
        date: "2026-12-15",
        planId: "p-1",
        entryId: "tx-1",
        description: "Refrigerador",
        accountId: "card-1",
        accountName: "Visa Banco",
        cardId: "card-1",
        number: 3,
        installments: 6,
        amount: money("$104.500"),
        paymentListed: true,
      },
      ...Array.from({ length: n }, (_, i) => ({ type: "occurrence" as const, ...occ(light, `2027-01-${String(10 + i)}`) })),
    ],
  });

  it("lists Rust's items with their kind, window dates and amounts; at most 8 rows", async () => {
    api.report.upcoming.mockResolvedValue(upcoming(6));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByText("Atrasado")).toBeInTheDocument();
    expect(api.report.upcoming).toHaveBeenCalledWith({ days: 30, view: "combined" });
    expect(within(card).getByText("20–25 dic")).toBeInTheDocument();
    expect(within(card).getByRole("link", { name: "Visa Banco — pago" })).toBeInTheDocument();
    expect(within(card).getByRole("link", { name: "Refrigerador 3 de 6" })).toBeInTheDocument();
    expect(within(card).getByText("≈ $3.000.000 ± 5,0 %")).toBeInTheDocument();
    await inEnglish(() => expect(within(card).getByText("≈ $3.000.000 ± 5.0%")).toBeInTheDocument());
    expect(within(card).getByText("Cuota")).toBeInTheDocument();
    expect(within(card).getAllByRole("listitem").filter((li) => li.querySelector("[data-upcoming]"))).toHaveLength(8);
    expect(within(card).getByText("y 2 más")).toBeInTheDocument();
    expect(within(card).getByRole("link", { name: "Ver recurrentes" })).toBeInTheDocument();
  });

  it("P1b (DEC-126): a card payment shows what is left to pay, not its billed amount", async () => {
    api.report.upcoming.mockResolvedValue(upcoming(0));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const row = (await within(card).findByRole("link", { name: "Visa Banco — pago" })).closest("li")!;
    expect(within(row).getByText("$412.300")).toBeInTheDocument();
    expect(within(card).queryByText("$500.000")).not.toBeInTheDocument();
  });

  it("X-116: a card's overdue debt is its own row, marked Atrasado, beside its next payment", async () => {
    const dto = upcoming(0);
    const next = dto.items.find((i) => i.type === "card_due")!;
    dto.items = [{ ...next, date: "2026-11-15", billed: money("$90.000"), leftToPay: money("$80.000"), overdue: true }, next];
    api.report.upcoming.mockResolvedValue(dto);
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const rows = (await within(card).findAllByRole("link", { name: "Visa Banco — pago" })).map((l) => l.closest("li")!);
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText("Atrasado")).toBeInTheDocument();
    expect(within(rows[0]!).getByText("$80.000")).toBeInTheDocument();
    expect(within(rows[1]!).queryByText("Atrasado")).not.toBeInTheDocument();
    expect(within(rows[1]!).getByText("$412.300")).toBeInTheDocument();
  });

  it("a card's payment and its installments link to the card's page by cardId; rules and Ver recurrentes to Recurrentes", async () => {
    const dto = upcoming(0);
    // A linked USD section's items open its CLP card's page: the UI follows `cardId`, not `accountId`.
    dto.items = dto.items.map((i) => (i.type === "occurrence" ? i : { ...i, accountId: "usd-1", cardId: "card-1" }));
    api.report.upcoming.mockResolvedValue(dto);
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const href = async (name: string) => (await within(card).findByRole("link", { name })).getAttribute("href");
    expect(await href("Visa Banco — pago")).toMatch(/\/cards\/card-1$/);
    expect(await href("Refrigerador 3 de 6")).toMatch(/\/cards\/card-1$/);
    expect(await href("Arriendo")).toMatch(/\/recurring$/);
    expect(await href("Sueldo")).toMatch(/\/recurring$/);
    expect(await href("Ver recurrentes")).toMatch(/\/recurring$/);
  });

  it.each(["Visa Banco — pago", "Refrigerador 3 de 6"])("%s lands focus on the card page's title (R13)", async (name) => {
    const visa = account("card-1", "Visa Banco", "credit_card", "-$500.000");
    api.account.list.mockResolvedValue([checking, visa]);
    api.account.get.mockResolvedValue({ account: visa.account, balance: visa.balance, openingBalance: null });
    api.card.summary.mockRejectedValue(NA());
    api.report.upcoming.mockResolvedValue(upcoming(0));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    fireEvent.click(await within(card).findByRole("link", { name }));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Visa Banco" })).toHaveFocus());
  });

  it("an installment inside a listed card payment says so under its name, its amount muted", async () => {
    api.report.upcoming.mockResolvedValue(upcoming(0));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const row = (await within(card).findByRole("link", { name: "Refrigerador 3 de 6" })).closest("li")!;
    expect(within(row).getByText("Incluida en el pago de Visa Banco.")).toHaveClass("text-xs", "text-muted-foreground");
    expect(row.closest("li")).toHaveClass("min-h-13"); // two lines: at least 52px (Design/DEC-1010)
    const other = within(card).getAllByRole("listitem").find((li) => li !== row && within(li).queryByRole("link"))!;
    expect(other).toHaveClass("h-9");
    // Every row shares the list's columns, so the amounts end at one edge (measured in a browser).
    for (const li of [row, other]) expect(li).toHaveClass("grid-cols-subgrid", "col-span-full");
    expect(within(row).getByText("$104.500")).toHaveClass("text-muted-foreground");
    expect(within(card).getAllByText(/Incluida en el pago/)).toHaveLength(1);
    expect(within(card).getByText("$412.300")).not.toHaveClass("text-muted-foreground");
  });

  it("an installment whose card payment is not listed has no note and a normal amount", async () => {
    const dto = upcoming(0);
    dto.items = dto.items.flatMap((i) => (i.type === "installment" ? [{ ...i, paymentListed: false }] : []));
    api.report.upcoming.mockResolvedValue(dto);
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByText("$104.500")).not.toHaveClass("text-muted-foreground");
    expect(within(card).queryByText(/Incluida en el pago/)).not.toBeInTheDocument();
  });

  it("not available (P1 not merged): the Hourglass block in the card; empty: its line", async () => {
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("empty: Nada pendiente", async () => {
    api.report.upcoming.mockResolvedValue({ items: [], excluded: [], converted: [] });
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByText("Nada pendiente en los próximos 30 días.")).toBeInTheDocument();
  });
});

describe("Iteration 2 remediation (ledger slices)", () => {
  const openPost = async (index = 1) => {
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[index]!);
    return screen.findByRole("dialog");
  };

  it("F1: a Vincular VALIDATION that is not 'already linked' shows the form-level copy, not 'ya está vinculado'", async () => {
    api.recurring.candidates.mockResolvedValue([candidate]);
    api.recurring.link.mockRejectedValueOnce(new ApiError("VALIDATION", "nc", { entryId: "errors.field.notCandidate" }));
    await page();
    const dialog = await openPost();
    fireEvent.click(await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Vincular" }));
    // DEC-127: notCandidate reads as its own copy, not the generic VALIDATION one.
    expect(
      await within(dialog).findByText(
        "Ese movimiento no coincide con la cuenta, la categoría o las fechas de la regla; elige otro",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).queryByText("Revisa los datos ingresados.")).not.toBeInTheDocument();
    expect(within(dialog).queryByText("Ese movimiento ya está vinculado. Elige otro.")).not.toBeInTheDocument();
  });

  it("D1 F1: a Vincular notCandidate whose refetch drops the candidate shows the answer's copy, not 'ya no está disponible'", async () => {
    api.recurring.candidates.mockResolvedValueOnce([candidate]).mockResolvedValue([]);
    api.recurring.link.mockRejectedValueOnce(new ApiError("VALIDATION", "nc", { entryId: "errors.field.notCandidate" }));
    await page();
    const dialog = await openPost();
    fireEvent.click(await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Vincular" }));
    expect(
      await within(dialog).findByText(
        "Ese movimiento no coincide con la cuenta, la categoría o las fechas de la regla; elige otro",
      ),
    ).toBeInTheDocument();
    // The group falls back to a new entry once the refetch drops the candidate (it answers after
    // the message), and the answer's message stays.
    expect(await within(dialog).findByRole("button", { name: "Registrar" })).toBeInTheDocument();
    expect(within(dialog).queryByText("Ese movimiento ya no está disponible.")).not.toBeInTheDocument();
  });

  it("F6: after NOT_FOUND the dialog stays open and locked until the list refetch answers, then closes", async () => {
    await page();
    const dialog = await openPost(0);
    let answer!: () => void;
    api.recurring.sinceLastRun.mockImplementation(
      () => new Promise((resolve) => (answer = () => resolve([...pending]))),
    );
    api.recurring.post.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(api.recurring.sinceLastRun).toHaveBeenCalled());
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    // Locked by aria-disabled, never the native disabled that drops focus (R4, DEC-115).
    expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveAttribute("aria-disabled", "true");
    api.recurring.sinceLastRun.mockImplementation(() => Promise.resolve([...pending]));
    await act(async () => answer());
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});

describe("F7: criteria sub-clauses (AC2–AC10)", () => {
  const INTERNAL = () => new ApiError("INTERNAL", "x");
  const SOMETHING = "Algo salió mal. Intenta de nuevo.";
  const openMenu = async (name: string) => {
    const trigger = await within(rulesCard()).findByRole("button", { name: `Más acciones para ${name}` });
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    return trigger;
  };
  const openPost = async (index = 0) => {
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[index]!);
    return screen.findByRole("dialog");
  };

  it("AC2: a rules load error offers Reintentar, which loads them", async () => {
    api.recurring.list.mockRejectedValueOnce(INTERNAL());
    await page();
    expect(await within(rulesCard()).findByText(SOMETHING)).toBeInTheDocument();
    fireEvent.click(within(rulesCard()).getByRole("button", { name: "Reintentar" }));
    expect(await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" })).toBeInTheDocument();
  });

  it("AC2: a failed refetch keeps the rows and says so with a toast", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    api.recurring.list.mockRejectedValue(INTERNAL());
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(toastSpy.error).toHaveBeenCalledWith(SOMETHING));
    expect(within(rulesCard()).getByRole("button", { name: "Editar Arriendo" })).toBeInTheDocument();
  });

  it("AC2: the row menu's Editar… opens that rule's editor", async () => {
    await page();
    await openMenu("Luz");
    fireEvent.click(await screen.findByRole("menuitem", { name: "Editar…" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    expect(within(dialog).getByLabelText("Nombre")).toHaveValue("Luz");
  });

  it("AC3: choosing an account in another currency clears Monto", async () => {
    api.account.list.mockResolvedValue([checking, savings, account("acc-usd", "Cuenta dólares", "checking", "US$100", { currency: "USD" })]);
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    await within(dialog).findByRole("option", { name: "Cuenta dólares" });
    expect(within(dialog).getByLabelText("Monto")).toHaveValue("$650.000");
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "acc-usd" } });
    await waitFor(() => expect(within(dialog).getByLabelText("Monto")).toHaveValue(""));
  });

  it("AC3: NOT_FOUND on an edit closes the editor, refetches and toasts", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    const calls = api.recurring.list.mock.calls.length;
    api.recurring.upsert.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.error).toHaveBeenCalledWith("Esta regla ya no existe.");
    expect(api.recurring.list.mock.calls.length).toBeGreaterThan(calls);
  });

  it("AC3: NOT_IMPLEMENTED shows in the editor, which stays open", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    api.recurring.upsert.mockRejectedValueOnce(NA());
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(await within(dialog).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("AC3: Cancelar returns focus to the opener", async () => {
    await page();
    const opener = await within(rulesCard()).findByRole("button", { name: "Editar Luz" });
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(opener).toHaveFocus());
  });

  it("AC4: the delete dialog focuses Cancelar, cancel returns to the menu button, NOT_FOUND counts as deleted", async () => {
    await page();
    const trigger = await openMenu("Arriendo");
    fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
    let dialog = await screen.findByRole("dialog", { name: "Eliminar «Arriendo»" });
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveFocus());
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(trigger).toHaveFocus());
    await openMenu("Arriendo");
    fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
    dialog = await screen.findByRole("dialog", { name: "Eliminar «Arriendo»" });
    api.recurring.delete.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.plain).toHaveBeenCalledWith("Regla eliminada");
  });

  it("AC5: since last run not available shows the Hourglass", async () => {
    api.recurring.sinceLastRun.mockRejectedValue(NA());
    await page();
    expect(await within(sinceCard()).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("AC5: a since-last-run load error offers Reintentar", async () => {
    api.recurring.sinceLastRun.mockRejectedValueOnce(INTERNAL());
    await page();
    expect(await within(sinceCard()).findByText(SOMETHING)).toBeInTheDocument();
    fireEvent.click(within(sinceCard()).getByRole("button", { name: "Reintentar" }));
    expect(await within(sinceCard()).findAllByRole("button", { name: /^Registrar / })).toHaveLength(2);
  });

  it("AC6: a VALIDATION after which the occurrence is gone closes Registrar with a toast", async () => {
    await page();
    const dialog = await openPost(0);
    api.recurring.post.mockImplementationOnce(() => {
      pending = pending.slice(1);
      return Promise.reject(new ApiError("VALIDATION", "x"));
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.error).toHaveBeenCalledWith("Revisa los datos ingresados.");
  });

  it("DEC-127: a VALIDATION naming its field's code closes Registrar with that code's copy as the toast", async () => {
    await page();
    const dialog = await openPost(0);
    api.recurring.post.mockImplementationOnce(() => {
      pending = pending.slice(1);
      return Promise.reject(new ApiError("VALIDATION", "x", { occurrenceDate: "errors.field.notActionable" }));
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.error).toHaveBeenCalledWith("Primero registra u omite la fecha pendiente más antigua de esta regla");
  });

  it("DEC-127: a VALIDATION naming a field the dialog lacks shows that code's copy as the form message", async () => {
    await page();
    const dialog = await openPost(0);
    api.recurring.post.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { occurrenceDate: "errors.field.noLaterOccurrence" }),
    );
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(
      await within(dialog).findByText("La regla no tiene más fechas; revisa la próxima fecha y la frecuencia"),
    ).toBeInTheDocument();
  });

  it("AC6: another VALIDATION stays as the form message; NOT_IMPLEMENTED says not available", async () => {
    await page();
    const dialog = await openPost(0);
    api.recurring.post.mockRejectedValueOnce(new ApiError("VALIDATION", "x"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(await within(dialog).findByText("Revisa los datos ingresados.")).toBeInTheDocument();
    api.recurring.post.mockRejectedValueOnce(NA());
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(await within(dialog).findByText("Aún no disponible")).toBeInTheDocument();
  });

  it("AC6 (R4): while Registrar is in flight, Esc and Cancelar do not close it", async () => {
    await page();
    const dialog = await openPost(0);
    api.recurring.post.mockImplementationOnce(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    // Locked by aria-disabled, never the native disabled that drops focus (R4, DEC-115).
    await waitFor(() => expect(cancel).toHaveAttribute("aria-disabled", "true"));
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    fireEvent.click(cancel);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("AC6: a chosen candidate that disappears goes back to a new entry and says so", async () => {
    const qc = testQueryClient();
    api.recurring.candidates.mockResolvedValueOnce([candidate]).mockResolvedValue([]);
    renderApp("/recurring", qc);
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    const dialog = await openPost(1);
    const pick = await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200");
    fireEvent.click(pick);
    await act(() => qc.invalidateQueries({ queryKey: ["recurring", "candidates"] }));
    expect(await within(dialog).findByText("Ese movimiento ya no está disponible.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Registrar" })).toBeInTheDocument();
  });

  it("D1 F17: a Registrar VALIDATION message does not hide a later candidate-gone (only a Vincular answer's refetch keeps it)", async () => {
    const qc = testQueryClient();
    api.recurring.candidates.mockResolvedValue([candidate]);
    api.recurring.post.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { occurrenceDate: "errors.field.notActionable" }));
    renderApp("/recurring", qc);
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    const dialog = await openPost(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(
      await within(dialog).findByText("Primero registra u omite la fecha pendiente más antigua de esta regla"),
    ).toBeInTheDocument();
    fireEvent.click(await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200"));
    api.recurring.candidates.mockResolvedValue([]);
    await act(() => qc.invalidateQueries({ queryKey: ["recurring", "candidates"] }));
    expect(await within(dialog).findByText("Ese movimiento ya no está disponible.")).toBeInTheDocument();
  });

  it("D1 F17: after a Vincular answer, choosing another candidate that later disappears says it is gone", async () => {
    const qc = testQueryClient();
    const other = { ...candidate, id: "tx-enel-2", date: "2026-11-14", description: "ENEL OTRO" };
    api.recurring.candidates.mockResolvedValue([candidate, other]);
    api.recurring.link.mockRejectedValueOnce(new ApiError("VALIDATION", "nc", { entryId: "errors.field.notCandidate" }));
    renderApp("/recurring", qc);
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    const dialog = await openPost(1);
    fireEvent.click(await within(dialog).findByLabelText("13 nov · ENEL PAGO EN LINEA · -$58.200"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Vincular" }));
    expect(
      await within(dialog).findByText(
        "Ese movimiento no coincide con la cuenta, la categoría o las fechas de la regla; elige otro",
      ),
    ).toBeInTheDocument();
    fireEvent.click(within(dialog).getByLabelText("14 nov · ENEL OTRO · -$58.200"));
    api.recurring.candidates.mockResolvedValue([candidate]);
    await act(() => qc.invalidateQueries({ queryKey: ["recurring", "candidates"] }));
    expect(await within(dialog).findByText("Ese movimiento ya no está disponible.")).toBeInTheDocument();
  });

  it("AC7: Omitir NOT_FOUND closes with its toast", async () => {
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    api.recurring.skip.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(toastSpy.error).toHaveBeenCalledWith("Esta fecha ya no está pendiente.");
  });

  it("DEC-127: an Omitir VALIDATION that keeps the occurrence shows its code's copy as the form message", async () => {
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    api.recurring.skip.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { occurrenceDate: "errors.field.notActionable" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    expect(
      await within(dialog).findByText("Primero registra u omite la fecha pendiente más antigua de esta regla"),
    ).toBeInTheDocument();
  });

  it("DEC-127: a Buscar patrones invalidRange reads as its own toast", async () => {
    api.recurring.detect.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { from: "errors.field.invalidRange" }));
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    await waitFor(() =>
      expect(toastSpy.error).toHaveBeenCalledWith("La fecha de inicio es posterior a la de término; elige otra"),
    );
  });

  it("D1 F4: rangeOrder shows under Mínimo with its own copy", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    api.recurring.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { "amount.min": "errors.field.rangeOrder" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    const text = await within(dialog).findByText("El mínimo es mayor que el máximo; corrige uno de los dos");
    expect(within(dialog).getByLabelText("Mínimo")).toHaveAttribute("aria-invalid", "true");
    expect(within(dialog).getByLabelText("Mínimo").getAttribute("aria-describedby")).toContain(text.closest("[id]")!.id);
  });

  it("X-113: a refused save scrolls the first field with an error into view, message included, and focuses it (M9/DEC-967)", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    const message = "El mínimo es mayor que el máximo; corrige uno de los dos";
    const shown: { text: string | null; hasInput: boolean }[] = [];
    const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      shown.push({ text: this.textContent, hasInput: this.contains(within(dialog).getByLabelText("Mínimo")) });
    });
    try {
      const save = within(dialog).getByRole("button", { name: "Guardar" });
      act(() => save.focus());
      for (const times of [1, 2]) {
        // The same refusal twice: the user may have scrolled away between them.
        api.recurring.upsert.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { "amount.min": "errors.field.rangeOrder" }));
        fireEvent.click(save);
        await waitFor(() => expect(shown).toHaveLength(times));
        expect(shown.at(-1)!.text).toContain(message);
        expect(shown.at(-1)!.hasInput).toBe(true);
        expect(within(dialog).getByLabelText("Mínimo")).toHaveFocus();
      }
    } finally {
      scroll.mockRestore();
    }
  });

  it("D1 F4: in English, a form-level message and a toast read the code's en copy", async () => {
    act(() => chooseLanguage("en")); // a device choice: bootstrap would re-apply the household es-CL
    try {
      api.recurring.detect.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { from: "errors.field.invalidRange" }));
      renderApp("/recurring");
      await screen.findByRole("heading", { level: 1, name: "Recurring" });
      fireEvent.click(screen.getByRole("button", { name: "Find patterns" }));
      await waitFor(() => expect(toastSpy.error).toHaveBeenCalledWith("The start date is after the end date; choose another"));
      const since = screen.getByRole("region", { name: "Since last time" });
      fireEvent.click((await within(since).findAllByRole("button", { name: /^Skip / }))[0]!);
      const dialog = await screen.findByRole("dialog");
      api.recurring.skip.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { occurrenceDate: "errors.field.notActionable" }));
      fireEvent.click(within(dialog).getByRole("button", { name: "Skip" }));
      expect(await within(dialog).findByText("First record or skip this rule's oldest pending date")).toBeInTheDocument();
    } finally {
      localStorage.removeItem("mrk.uiLanguage");
      loadLanguagePreference(); // no device choice again
      await act(() => i18n.changeLanguage("es-CL"));
    }
  });

  it("AC8: Buscar patrones is busy while it runs and a second press does nothing", async () => {
    api.recurring.detect.mockImplementation(() => new Promise(() => {}));
    await page();
    const button = screen.getByRole("button", { name: "Buscar patrones" });
    fireEvent.click(button);
    await waitFor(() => expect(button).toHaveAttribute("aria-busy", "true"));
    expect(button).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(button);
    expect(api.recurring.detect).toHaveBeenCalledTimes(1);
  });

  it("AC8: a detection error keeps the card shown", async () => {
    api.recurring.detect.mockResolvedValueOnce([suggestion("k1", "NETFLIX")]).mockRejectedValueOnce(INTERNAL());
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    const card = await screen.findByRole("region", { name: "Sugerencias" });
    await within(card).findByText("NETFLIX");
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    await waitFor(() => expect(toastSpy.error).toHaveBeenCalledWith(SOMETHING));
    expect(within(screen.getByRole("region", { name: "Sugerencias" })).getByText("NETFLIX")).toBeInTheDocument();
  });

  it("AC8: a detection answer that arrives after leaving the page is dropped, an error with no toast", async () => {
    let fail!: (e: unknown) => void;
    api.recurring.detect.mockImplementation(() => new Promise((_, reject) => (fail = reject)));
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    fireEvent.click(screen.getByRole("link", { name: "Resumen" }));
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    await act(async () => fail(new ApiError("INTERNAL", "x")));
    expect(toastSpy.error).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("link", { name: "Recurrentes" }));
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    await act(async () => {});
    expect(screen.queryByRole("region", { name: "Sugerencias" })).not.toBeInTheDocument();
  });

  it("AC8: a Descartar error toasts and keeps the suggestion", async () => {
    api.recurring.detect.mockResolvedValue([suggestion("k1", "NETFLIX")]);
    api.recurring.dismiss.mockRejectedValueOnce(INTERNAL());
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    const card = await screen.findByRole("region", { name: "Sugerencias" });
    fireEvent.click(await within(card).findByRole("button", { name: /^Descartar / }));
    await waitFor(() => expect(toastSpy.error).toHaveBeenCalledWith(SOMETHING));
    expect(within(card).getByText("NETFLIX")).toBeInTheDocument();
  });

  it("AC9: no pending occurrences, no banner", async () => {
    pending = [];
    renderApp("/");
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    await waitFor(() => expect(api.recurring.sinceLastRun).toHaveBeenCalled());
    await act(async () => {});
    expect(screen.queryByRole("link", { name: "Revisar" })).not.toBeInTheDocument();
  });

  it("AC10: Próximos shows even when the other Resumen cards fail", async () => {
    api.report.cashFlow.mockRejectedValue(INTERNAL());
    api.report.spending.mockRejectedValue(INTERNAL());
    api.report.upcoming.mockResolvedValue({ excluded: [], converted: [], items: [{ type: "occurrence", ...occ(light, "2026-12-12") }] });
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    expect(await within(card).findByRole("link", { name: "Luz" })).toBeInTheDocument();
  });
});

describe("Iteration 2 minors", () => {
  const openPostAt = async (index: number) => {
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[index]!);
    return screen.findByRole("dialog");
  };
  const detectWith = async (...items: RecurringSuggestionDto[]) => {
    api.recurring.detect.mockResolvedValue(items);
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    return screen.findByRole("region", { name: "Sugerencias" });
  };

  it("F2: focus moved elsewhere while Descartar runs stays there (R10)", async () => {
    let answer!: () => void;
    api.recurring.dismiss.mockImplementation(() => new Promise<null>((r) => (answer = () => r(null))));
    const card = await detectWith(suggestion("k1", "NETFLIX"), suggestion("k2", "SPOTIFY"));
    const [first] = await within(card).findAllByRole("button", { name: /^Descartar / });
    first!.focus();
    fireEvent.click(first!);
    const elsewhere = within(rulesCard()).getByRole("button", { name: "Editar Luz" });
    elsewhere.focus();
    await act(async () => answer());
    await waitFor(() => expect(within(card).queryByText("NETFLIX")).not.toBeInTheDocument());
    await act(() => new Promise((r) => setTimeout(r, 10)));
    expect(elsewhere).toHaveFocus();
  });

  it("F3: Descartar in flight is busy and a second press sends nothing (R4, R5)", async () => {
    api.recurring.dismiss.mockImplementation(() => new Promise(() => {}));
    const card = await detectWith(suggestion("k1", "NETFLIX"), suggestion("k2", "SPOTIFY"));
    const [first, second] = await within(card).findAllByRole("button", { name: /^Descartar / });
    fireEvent.click(first!);
    await waitFor(() => expect(first).toHaveAttribute("aria-busy", "true"));
    expect(first).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(first!);
    fireEvent.click(second!);
    expect(api.recurring.dismiss).toHaveBeenCalledTimes(1);
  });

  it("F4: a rule whose day is the start date's keeps monthDay null when Día is left alone", async () => {
    rules = [rule({ id: "r-31", name: "Fin de mes", recurrence: { freq: "monthly", interval: 1, monthDay: null }, nextDate: "2027-02-28" })];
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Fin de mes" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Fin de mes 2" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(api.recurring.upsert.mock.calls[0]![0].recurrence).toEqual({ freq: "monthly", interval: 1, monthDay: null });
  });

  it("F23: a Próximos refetch that fails over shown rows keeps them, with Reintentar; focus stays (R9 a)", async () => {
    const qc = testQueryClient();
    api.report.upcoming.mockResolvedValueOnce(upItems(light, salary)).mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderApp("/", qc);
    const card = await screen.findByRole("region", { name: "Próximos" });
    const luz = await within(card).findByRole("link", { name: "Luz" });
    luz.focus();
    await act(() => qc.invalidateQueries({ queryKey: ["report", "upcoming"] }));
    await within(card).findByRole("button", { name: "Reintentar" });
    expect(within(card).getByRole("link", { name: "Luz" })).toBe(luz);
    expect(luz).toHaveFocus();
  });

  it("F8: Próximos failing with no rows shown shows Reintentar in place of the rows", async () => {
    api.report.upcoming.mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    await within(card).findByRole("button", { name: "Reintentar" });
    expect(within(card).queryByText("Cargando…")).not.toBeInTheDocument();
  });

  it("F29: Reintentar that loads the rows moves focus to the first row, never the body", async () => {
    api.report.upcoming.mockRejectedValueOnce(new ApiError("INTERNAL", "x")).mockResolvedValue(upItems(light, salary));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const retry = await within(card).findByRole("button", { name: "Reintentar" });
    retry.focus();
    fireEvent.click(retry);
    await waitFor(() => expect(within(card).getByRole("link", { name: "Luz" })).toHaveFocus());
  });

  it("F32: switching apps (a window blur) keeps Próximos' focus memory: a removed row hands focus on", async () => {
    const qc = testQueryClient();
    api.report.upcoming.mockResolvedValueOnce(upItems(light, salary)).mockResolvedValueOnce(upItems(salary));
    renderApp("/", qc);
    const card = await screen.findByRole("region", { name: "Próximos" });
    const luz = await within(card).findByRole("link", { name: "Luz" });
    luz.focus();
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    fireEvent.blur(luz, { relatedTarget: null });
    hasFocus.mockRestore();
    await act(() => qc.invalidateQueries({ queryKey: ["report", "upcoming"] }));
    await waitFor(() => expect(within(card).getByRole("link", { name: "Sueldo" })).toHaveFocus());
  });

  it("F9: a Próximos refetch returns focus by item id, and not after focus left to blank page", async () => {
    const qc = testQueryClient();
    api.report.upcoming.mockResolvedValueOnce(upItems(light, salary)).mockResolvedValueOnce(upItems(rule(), light, salary));
    renderApp("/", qc);
    const card = await screen.findByRole("region", { name: "Próximos" });
    (await within(card).findByRole("link", { name: "Sueldo" })).focus();
    await act(() => qc.invalidateQueries({ queryKey: ["report", "upcoming"] }));
    await within(card).findByRole("link", { name: "Arriendo" });
    await waitFor(() => expect(within(card).getByRole("link", { name: "Sueldo" })).toHaveFocus());
    // A click on blank page area leaves the region: the next refetch moves nothing.
    api.report.upcoming.mockResolvedValueOnce(upItems(salary));
    const link = within(card).getByRole("link", { name: "Sueldo" });
    fireEvent.blur(link, { relatedTarget: null });
    link.blur();
    await act(() => qc.invalidateQueries({ queryKey: ["report", "upcoming"] }));
    await waitFor(() => expect(within(card).queryByRole("link", { name: "Luz" })).not.toBeInTheDocument());
    expect(document.body).toHaveFocus();
  });

  it("F10: a saved rule the failed refetch cannot show leaves focus where it rests (R6)", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    const opener = screen.getByRole("button", { name: "Nueva regla" });
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Agua" } });
    await within(dialog).findByRole("option", { name: "Servicios básicos" });
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "acc-1" } });
    fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-util" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "18.500" } });
    api.recurring.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(toastSpy.error).toHaveBeenCalled());
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(opener).toHaveFocus();
  });

  it("F11: after NOT_FOUND removes its row, focus rests on the page title, never the body, until the list settles", async () => {
    await page();
    const dialog = await openPostAt(0);
    api.recurring.list.mockImplementation(() => new Promise(() => {}));
    api.recurring.post.mockImplementationOnce(() => {
      pending = pending.slice(1);
      return Promise.reject(new ApiError("NOT_FOUND", "gone"));
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.getByRole("heading", { level: 1, name: "Recurrentes" })).toHaveFocus();
  });

  it("F12: a refetch that fails for both cards after an action says so once", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    api.recurring.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.recurring.sinceLastRun.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(toastSpy.error).toHaveBeenCalled());
    await act(() => new Promise((r) => setTimeout(r, 30)));
    expect(toastSpy.error).toHaveBeenCalledTimes(1);
  });

  it("F12: NOT_FOUND with failing reads shows its own toast and the failure once", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    const dialog = await openPostAt(0);
    api.recurring.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.recurring.sinceLastRun.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.recurring.post.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await act(() => new Promise((r) => setTimeout(r, 30)));
    expect(toastSpy.error.mock.calls.map((c) => c[0])).toEqual(["Esta fecha ya no está pendiente.", "Algo salió mal. Intenta de nuevo."]);
  });

  it("F13: a modifier click on Revisar does not navigate and leaves no title-focus request behind", async () => {
    renderApp("/");
    const revisar = await screen.findByRole("link", { name: "Revisar" });
    fireEvent.click(revisar, { metaKey: true });
    const nav = screen.getByRole("link", { name: "Recurrentes" });
    nav.focus();
    fireEvent.click(nav);
    await screen.findByRole("heading", { level: 1, name: "Recurrentes" });
    await act(async () => {});
    expect(screen.getByRole("heading", { level: 1, name: "Recurrentes" })).not.toHaveFocus();
  });

  it("F15: an editor opened before accounts and categories load shows the rule's once they arrive", async () => {
    let accountsArrive!: () => void;
    api.account.list.mockImplementation(() => new Promise((r) => (accountsArrive = () => r([checking, savings]))));
    let treesArrive!: () => void;
    const treesReady = new Promise<void>((r) => (treesArrive = r));
    api.category.tree.mockImplementation(async ({ kind }: { kind: "expense" | "income" }) => {
      await treesReady;
      return tree(kind);
    });
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    await act(async () => {
      accountsArrive();
      treesArrive();
    });
    await within(dialog).findByRole("option", { name: "Servicios básicos" });
    await waitFor(() => expect(within(dialog).getByLabelText("Cuenta")).toHaveValue("acc-1"));
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("cat-util");
  });

  it("F18: saving an edit of a rule in the middle of the list focuses that rule's name, by its id", async () => {
    api.recurring.upsert.mockImplementationOnce((input: { id?: string; name: string }) => {
      rules = rules.map((r) => (r.id === input.id ? { ...r, name: input.name } : r));
      return Promise.resolve(rules.find((r) => r.id === input.id)!);
    });
    await page();
    // Opened from the row menu, so the opener (the menu button) is not the target (F26).
    const trigger = await within(rulesCard()).findByRole("button", { name: "Más acciones para Luz" });
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Editar…" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Luz hogar" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(within(rulesCard()).getByRole("button", { name: "Editar Luz hogar" })).toHaveFocus());
  });

  it("F20: the banner's status region is filled once per launch, even when the count changes", async () => {
    const qc = testQueryClient();
    renderApp("/", qc);
    const two = "Tienes 2 movimientos recurrentes pendientes desde la última vez.";
    await waitFor(() => expect(screen.getAllByRole("status").some((r) => r.textContent === two)).toBe(true));
    pending = [...pending, occ(salary, "2026-12-31")];
    await act(() => qc.invalidateQueries({ queryKey: ["recurring", "sinceLastRun"] }));
    await screen.findByText("Tienes 3 movimientos recurrentes pendientes desde la última vez.", { selector: "p" });
    expect(screen.getAllByRole("status").some((r) => r.textContent === two)).toBe(true);
    expect(screen.getAllByRole("status").some((r) => r.textContent?.includes("Tienes 3"))).toBe(false);
  });

  it("F21: once a post has answered, another row's Omitir works while the list refetches", async () => {
    await page();
    const dialog = await openPostAt(0);
    api.recurring.sinceLastRun.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const omitir = within(sinceCard()).getAllByRole("button", { name: /^Omitir / });
    fireEvent.click(omitir[omitir.length - 1]!);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  it("F16: past 50 rows, Reglas and Desde la última vez render only the rows near the window (R3)", async () => {
    rules = Array.from({ length: 60 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
    pending = rules.map((r) => occ(r, r.nextDate));
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Regla 0" });
    expect(within(rulesCard()).getAllByRole("button", { name: /^Editar Regla/ }).length).toBeLessThan(60);
    await within(sinceCard()).findAllByRole("button", { name: /^Omitir / });
    expect(within(sinceCard()).getAllByRole("button", { name: /^Omitir / }).length).toBeLessThan(60);
  });

  it("F30: while the list refetches after Registrar, focus rests on the row's Registrar, never the body", async () => {
    await page();
    const reg = (await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[0]!;
    reg.focus();
    fireEvent.click(reg);
    const dialog = await screen.findByRole("dialog");
    api.recurring.sinceLastRun.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(reg).toHaveFocus());
  });

  it("F36: a Descartar pressed while a post's refetch runs keeps focus in Sugerencias (R10)", async () => {
    api.recurring.dismiss.mockResolvedValue(null);
    const card = await detectWith(suggestion("k1", "NETFLIX"), suggestion("k2", "SPOTIFY"));
    const dialog = await openPostAt(0);
    let release!: () => void;
    const answer = api.recurring.sinceLastRun.getMockImplementation()!;
    api.recurring.sinceLastRun.mockImplementation(() => new Promise((r) => (release = () => r(answer()))));
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const [first] = await within(card).findAllByRole("button", { name: /^Descartar / });
    first!.focus();
    fireEvent.click(first!);
    await waitFor(() => expect(within(card).queryByText("NETFLIX")).not.toBeInTheDocument());
    await act(async () => release());
    await waitFor(() => expect(within(card).getByRole("button", { name: /Crear regla/ })).toHaveFocus());
  });

  it("F39: a Registrar fetches since-last-run and the rules once", async () => {
    await page();
    const dialog = await openPostAt(0);
    const since = api.recurring.sinceLastRun.mock.calls.length;
    const list = api.recurring.list.mock.calls.length;
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(api.recurring.sinceLastRun.mock.calls.length - since).toBe(1);
    expect(api.recurring.list.mock.calls.length - list).toBe(1);
  });

  it("F31: an error answer (NOT_FOUND) fetches since-last-run once", async () => {
    await page();
    const dialog = await openPostAt(0);
    api.recurring.post.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { occurrenceDate: "errors.field.notPending" }));
    const since = api.recurring.sinceLastRun.mock.calls.length;
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(api.recurring.sinceLastRun.mock.calls.length - since).toBe(1);
  });

  describe("past 50 rows (virtualized, R3)", () => {
    // jsdom has no layout or scrolling: moving scrollY and firing scroll is what a browser does.
    const setScroll = (y: number) => {
      Object.defineProperty(window, "scrollY", { value: y, configurable: true });
      Object.defineProperty(window, "pageYOffset", { value: y, configurable: true });
      window.dispatchEvent(new Event("scroll"));
    };
    /** The user scrolls: the test awaits it, so it is wrapped in act. */
    const scrollTo = (y: number) => act(async () => setScroll(y));
    beforeEach(() => {
      // ... and the document is as tall as its rows, so a scroll is not clamped to the top.
      Object.defineProperty(document.documentElement, "scrollHeight", { value: 100_000, configurable: true });
      // The app scrolls (router scroll restoration, a reveal) from inside React's own work: no act
      // here, since an un-awaited act overlapping React's leaves its act queue open for later tests.
      vi.spyOn(window, "scrollTo").mockImplementation(((opts: ScrollToOptions) => setScroll(opts.top ?? 0)) as never);
    });
    afterEach(async () => {
      await scrollTo(0);
      Object.defineProperty(document.documentElement, "scrollHeight", { value: 0, configurable: true });
    });

    it("F24: deleting a scrolled-to rule focuses the next rule's name by its place in the list", async () => {
      rules = Array.from({ length: 60 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
      pending = [];
      await page();
      await within(rulesCard()).findByRole("button", { name: "Editar Regla 0" });
      await scrollTo(2000);
      const trigger = await within(rulesCard()).findByRole("button", { name: "Más acciones para Regla 40" });
      trigger.focus();
      fireEvent.keyDown(trigger, { key: "ArrowDown" });
      fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
      const dialog = await screen.findByRole("dialog", { name: "Eliminar «Regla 40»" });
      fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
      await waitFor(() => expect(within(rulesCard()).getByRole("button", { name: "Editar Regla 41" })).toHaveFocus());
    });

    it("F33: 50 rules all render; past 50 the spacers keep the list's full length (52px rows)", async () => {
      rules = Array.from({ length: 50 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
      pending = [];
      await page();
      await within(rulesCard()).findByRole("button", { name: "Editar Regla 0" });
      expect(within(rulesCard()).getAllByRole("button", { name: /^Editar Regla/ })).toHaveLength(50);
      cleanup();
      rules = Array.from({ length: 60 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
      await page();
      await within(rulesCard()).findByRole("button", { name: "Editar Regla 0" });
      await scrollTo(1000); // mid-list: rows are cut above and below
      const body = rulesCard().querySelector("tbody")!;
      const shown = within(rulesCard()).getAllByRole("button", { name: /^Editar Regla/ });
      const first = Number(shown[0]!.textContent!.replace(/\D/g, ""));
      const spacers = Array.from(body.querySelectorAll<HTMLElement>("tr[aria-hidden]")).map((r) => parseFloat(r.style.height));
      expect(first).toBeGreaterThan(0);
      expect(spacers).toHaveLength(2);
      expect(spacers[0]).toBe(first * 52);
      expect(spacers.reduce((a, b) => a + b, 0) + shown.length * 52).toBe(60 * 52);
    });

    it("F35: past 50 rows, Reglas and Desde la última vez give assistive tech their full size and each row's place", async () => {
      rules = Array.from({ length: 60 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
      pending = rules.map((r) => occ(r, r.nextDate));
      await page();
      const name = await within(rulesCard()).findByRole("button", { name: "Editar Regla 3" });
      expect(within(rulesCard()).getByRole("table")).toHaveAttribute("aria-rowcount", "61");
      expect(name.closest("tr")).toHaveAttribute("aria-rowindex", "5");
      const items = within(sinceCard()).getAllByRole("listitem");
      expect(items[3]).toHaveAttribute("aria-setsize", "60");
      expect(items[3]).toHaveAttribute("aria-posinset", "4");
    });

    it("F25: a saved rule outside the window is scrolled into view and its name takes focus", async () => {
      rules = Array.from({ length: 60 }, (_, i) => rule({ id: `r-${i}`, name: `Regla ${i}` }));
      pending = [];
      api.recurring.upsert.mockImplementationOnce((input: { name: string }) => {
        const saved = rule({ id: "r-new", name: input.name });
        rules = [...rules, saved];
        return Promise.resolve(saved);
      });
      await page();
      fireEvent.click(await screen.findByRole("button", { name: "Nueva regla" }));
      const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
      fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Última" } });
      await within(dialog).findByRole("option", { name: "Servicios básicos" });
      fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "acc-1" } });
      fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-util" } });
      fireEvent.change(within(dialog).getByLabelText("Próxima fecha"), { target: { value: "2026-12-31" } });
      fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "18.500" } });
      fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
      await waitFor(() => expect(within(rulesCard()).getByRole("button", { name: "Editar Última" })).toHaveFocus());
    });
  });
});


describe("fix/recurring-focus: D2, focus rests on the opener once a dialog closes (R11)", () => {
  const holdRules = () => api.recurring.list.mockImplementation(() => new Promise(() => {}));

  it("D2: after Guardar in a new rule, focus rests on Nueva regla while the rules refetch, never the body", async () => {
    await page();
    const opener = await screen.findByRole("button", { name: "Nueva regla" });
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
    fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Agua" } });
    await within(dialog).findByRole("option", { name: "Servicios básicos" });
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "acc-1" } });
    fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-util" } });
    fireEvent.change(within(dialog).getByLabelText("Próxima fecha"), { target: { value: "2026-12-28" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "18.500" } });
    holdRules();
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(opener).toHaveFocus());
  });

  it("D2: after Eliminar from the row menu, focus rests on that row's menu button while the rules refetch", async () => {
    await page();
    const trigger = await within(rulesCard()).findByRole("button", { name: "Más acciones para Luz" });
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
    const dialog = await screen.findByRole("dialog", { name: "Eliminar «Luz»" });
    holdRules();
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(trigger).toHaveFocus());
  });

  it("D2: after Omitir, focus rests on the row's Omitir while the list refetches", async () => {
    await page();
    const skip = (await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    api.recurring.sinceLastRun.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(skip).toHaveFocus());
  });

  const title = () => screen.getByRole("heading", { level: 1, name: "Recurrentes" });

  it("D2: focus is on the opener in the same commit that removes the dialog, before any timer runs", async () => {
    await page();
    const skip = (await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    let answerSkip!: () => void;
    api.recurring.skip.mockImplementation(() => new Promise<void>((r) => (answerSkip = r)));
    api.recurring.sinceLastRun.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(answerSkip).toBeTypeOf("function"));
    await act(async () => answerSkip()); // flushes React's work; Radix's close timeout has not run
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(skip).toHaveFocus();
  });


  it("D2: when the list that settles first removes the opener's row, focus rests on the title until the rules settle", async () => {
    await page();
    const skip = (await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    let answerSince!: () => void;
    api.recurring.sinceLastRun.mockImplementation(() => new Promise((r) => (answerSince = () => r(pending.slice(1)))));
    let answerRules!: () => void;
    api.recurring.list.mockImplementation(() => new Promise((r) => (answerRules = () => r([...rules]))));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(skip).toHaveFocus()); // resting on the opener, both reads in flight
    await act(async () => answerSince()); // the list settles first: the skipped row leaves
    await waitFor(() => expect(skip).not.toBeInTheDocument());
    expect(title()).toHaveFocus();
    await act(async () => answerRules());
    // No actionable row is left (Luz's window is ahead): DEC-112's next stop, Nueva regla.
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva regla" })).toHaveFocus());
  });

  it("F58: Esc on the delete confirm over the editor rests focus on the editor's Eliminar in that commit", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const editor = await screen.findByRole("dialog", { name: "Editar regla" });
    const del = within(editor).getByRole("button", { name: "Eliminar" });
    del.focus();
    fireEvent.click(del);
    const confirm = await screen.findByRole("dialog", { name: "Eliminar «Luz»" });
    fireEvent.keyDown(confirm, { key: "Escape" });
    await act(async () => {}); // the commit that removes the confirm; Radix's close timeout aside
    expect(screen.queryByRole("dialog", { name: "Eliminar «Luz»" })).not.toBeInTheDocument();
    expect(del).toHaveFocus();
  });

  it("F58: Cancelar on the delete confirm over the editor rests focus on the editor's Eliminar", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const editor = await screen.findByRole("dialog", { name: "Editar regla" });
    const del = within(editor).getByRole("button", { name: "Eliminar" });
    del.focus();
    fireEvent.click(del);
    const confirm = await screen.findByRole("dialog", { name: "Eliminar «Luz»" });
    fireEvent.click(within(confirm).getByRole("button", { name: "Cancelar" }));
    await act(async () => {});
    expect(del).toHaveFocus();
  });

  it("F60: focus moved to the row's other control, then the list that settles first removes the row: the title, never the body", async () => {
    await page();
    const skip = (await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!;
    const post = (await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    let answerSince!: () => void;
    api.recurring.sinceLastRun.mockImplementation(() => new Promise((r) => (answerSince = () => r(pending.slice(1)))));
    api.recurring.list.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(skip).toHaveFocus());
    post.focus(); // the user tabs to the same row's Registrar
    await act(async () => answerSince());
    await waitFor(() => expect(post).not.toBeInTheDocument());
    expect(title()).toHaveFocus();
  });

  it("F59: once nothing refetches after a dialog closes, a later refetch that removes its opener's row leaves focus alone", async () => {
    const qc = testQueryClient();
    renderApp("/recurring", qc);
    const skip = (await within(await screen.findByRole("region", { name: "Desde la última vez" })).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(skip).toHaveFocus());
    skip.blur(); // the user clicks blank page area
    api.recurring.sinceLastRun.mockImplementation(() => Promise.resolve(pending.slice(1)));
    await act(() => qc.invalidateQueries({ queryKey: ["recurring"] })); // a later sync
    await waitFor(() => expect(skip).not.toBeInTheDocument());
    expect(title()).not.toHaveFocus();
  });

  it("F59: after a write's reads have settled, a later refetch that removes the focused control's row leaves focus alone", async () => {
    const qc = testQueryClient();
    renderApp("/recurring", qc);
    const skip = (await within(await screen.findByRole("region", { name: "Desde la última vez" })).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    let answerSince!: () => void;
    api.recurring.sinceLastRun.mockImplementationOnce(() => new Promise((r) => (answerSince = () => r(pending.slice(1)))));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(skip).toHaveFocus()); // resting, the list in flight
    api.recurring.sinceLastRun.mockImplementation(() => Promise.resolve(pending.slice(1)));
    await act(async () => answerSince());
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva regla" })).toHaveFocus()); // settled
    const edit = within(rulesCard()).getByRole("button", { name: "Editar Luz" });
    edit.focus();
    edit.blur(); // the user clicks blank page area
    api.recurring.list.mockImplementation(() => Promise.resolve(rules.filter((r) => r.name !== "Luz")));
    await act(() => qc.invalidateQueries({ queryKey: ["recurring"] })); // a later sync
    await waitFor(() => expect(edit).not.toBeInTheDocument());
    expect(title()).not.toHaveFocus();
  });

  it("D2: a user who moved focus meanwhile is not pulled to the title when the opener's row leaves (R10)", async () => {
    await page();
    const skip = (await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!;
    skip.focus();
    fireEvent.click(skip);
    const dialog = await screen.findByRole("dialog");
    let answerSince!: () => void;
    api.recurring.sinceLastRun.mockImplementation(() => new Promise((r) => (answerSince = () => r(pending.slice(1)))));
    api.recurring.list.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Omitir" }));
    await waitFor(() => expect(skip).toHaveFocus());
    const search = screen.getByRole("button", { name: "Buscar patrones" });
    search.focus(); // the user tabs away, then clicks blank page area
    search.blur();
    await act(async () => answerSince());
    await waitFor(() => expect(skip).not.toBeInTheDocument());
    expect(title()).not.toHaveFocus();
  });

  it("D2: when the rules that settle first remove the deleted rule's menu button, focus rests on the title", async () => {
    await page();
    const trigger = await within(rulesCard()).findByRole("button", { name: "Más acciones para Luz" });
    trigger.focus();
    fireEvent.keyDown(trigger, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Eliminar…" }));
    const dialog = await screen.findByRole("dialog", { name: "Eliminar «Luz»" });
    let answerRules!: () => void;
    api.recurring.list.mockImplementation(
      () => new Promise((r) => (answerRules = () => r(rules.filter((rule) => rule.name !== "Luz")))),
    );
    api.recurring.sinceLastRun.mockImplementation(() => new Promise(() => {}));
    fireEvent.click(within(dialog).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(trigger).toHaveFocus()); // resting on the opener, both reads in flight
    await act(async () => answerRules()); // the rules settle first: Luz's row leaves
    await waitFor(() => expect(trigger).not.toBeInTheDocument());
    expect(title()).toHaveFocus();
  });
});

describe("fix/recurring-focus: D1, a write in flight keeps focus on what sent it (R4, DEC-115)", () => {
  const locked = (button: HTMLElement) => {
    expect(button).not.toBeDisabled();
    expect(button).toHaveAttribute("aria-disabled", "true");
  };

  it("D1: Guardar keeps focus, is aria-disabled and aria-busy; Guardar again and Cancelar do nothing", async () => {
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    await within(dialog).findByRole("option", { name: "Servicios básicos" });
    api.recurring.upsert.mockImplementation(() => new Promise(() => {}));
    const save = within(dialog).getByRole("button", { name: "Guardar" });
    save.focus();
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-busy", "true"));
    locked(save);
    expect(save).toHaveFocus();
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    locked(cancel);
    locked(within(dialog).getByRole("button", { name: "Eliminar" }));
    fireEvent.click(save);
    fireEvent.click(cancel);
    await act(() => new Promise((r) => setTimeout(r, 20))); // a second submit would land by now
    expect(api.recurring.upsert).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog", { name: "Editar regla" })).toBeInTheDocument();
  });

  it("D1: Registrar keeps focus, is aria-disabled and aria-busy; Registrar again and Cancelar do nothing", async () => {
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Registrar / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    api.recurring.post.mockImplementation(() => new Promise(() => {}));
    const submit = within(dialog).getByRole("button", { name: "Registrar" });
    submit.focus();
    fireEvent.click(submit);
    await waitFor(() => expect(submit).toHaveAttribute("aria-busy", "true"));
    locked(submit);
    expect(submit).toHaveFocus();
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    locked(cancel);
    fireEvent.click(submit);
    fireEvent.click(cancel);
    await act(() => new Promise((r) => setTimeout(r, 20))); // a second submit would land by now
    expect(api.recurring.post).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("D1: Omitir keeps focus, is aria-disabled and aria-busy; Omitir again and Cancelar do nothing", async () => {
    await page();
    fireEvent.click((await within(sinceCard()).findAllByRole("button", { name: /^Omitir / }))[0]!);
    const dialog = await screen.findByRole("dialog");
    api.recurring.skip.mockImplementation(() => new Promise(() => {}));
    const submit = within(dialog).getByRole("button", { name: "Omitir" });
    submit.focus();
    fireEvent.click(submit);
    await waitFor(() => expect(submit).toHaveAttribute("aria-busy", "true"));
    locked(submit);
    expect(submit).toHaveFocus();
    const cancel = within(dialog).getByRole("button", { name: "Cancelar" });
    locked(cancel);
    fireEvent.click(submit);
    fireEvent.click(cancel);
    await act(() => new Promise((r) => setTimeout(r, 20))); // a second submit would land by now
    expect(api.recurring.skip).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});

describe("fix/recurring-focus: F42, Reintentar over kept rows hands focus to the first row (R11 a)", () => {
  const failOnce = async (qc: ReturnType<typeof testQueryClient>) => {
    renderApp("/", qc);
    const card = await screen.findByRole("region", { name: "Próximos" });
    await within(card).findByRole("link", { name: "Luz" });
    await act(() => qc.invalidateQueries({ queryKey: ["report", "upcoming"] }));
    return card;
  };

  it("F42: Reintentar succeeding with the same rows moves focus to the first row, never the body", async () => {
    const qc = testQueryClient();
    api.report.upcoming
      .mockResolvedValueOnce(upItems(light, salary))
      .mockRejectedValueOnce(new ApiError("INTERNAL", "x"))
      .mockResolvedValue(upItems(light, salary));
    const card = await failOnce(qc);
    const retry = await within(card).findByRole("button", { name: "Reintentar" });
    retry.focus();
    fireEvent.click(retry);
    await waitFor(() => expect(within(card).queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument());
    await waitFor(() => expect(within(card).getByRole("link", { name: "Luz" })).toHaveFocus());
  });

  it("F42: a row focused before Reintentar does not pull focus back to it; the first row takes it", async () => {
    const qc = testQueryClient();
    api.report.upcoming
      .mockResolvedValueOnce(upItems(light, salary))
      .mockRejectedValueOnce(new ApiError("INTERNAL", "x"))
      .mockResolvedValue(upItems(salary, light));
    const card = await failOnce(qc);
    within(card).getByRole("link", { name: "Sueldo" }).focus();
    const retry = await within(card).findByRole("button", { name: "Reintentar" });
    retry.focus();
    fireEvent.click(retry);
    await waitFor(() => expect(within(card).queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument());
    await waitFor(() => expect(within(card).getByRole("link", { name: "Sueldo" })).toHaveFocus());
    expect(within(card).getAllByRole("link")[0]).toHaveAccessibleName("Sueldo");
  });
});

describe("X-214: cut names in the rules table and Próximos show a tooltip (DEC-247, DEC-259, DEC-273)", () => {
  const cut = stubCut();
  const longName = "Arriendo del departamento de la playa en temporada";
  const longSub = "Gasto fijo · Cuenta corriente · Vivienda";
  const tip = (name: string | RegExp) => screen.findByRole("tooltip", { name });
  const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));

  it("AC2: a cut rule name and its cut accounts line show on hover; keyboard focus on the row lists both; no native title", async () => {
    rules = [rule({ name: longName })];
    cut.add(longName).add(longSub);
    await page();
    const button = await within(rulesCard()).findByRole("button", { name: `Editar ${longName}` });
    const name = leafWith(longName, rulesCard());
    const sub = leafWith(longSub, rulesCard());
    expect(button).not.toHaveAttribute("title");
    expect(sub).not.toHaveAttribute("title");
    expect(sub.closest("[title]")).toBeNull();
    fireEvent.mouseOver(name);
    expect(await tip(longName)).toBeInTheDocument();
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    fireEvent.mouseLeave(name.closest("tr")!);
    fireEvent.mouseOver(sub);
    expect(await tip(longSub)).toBeInTheDocument();
    fireEvent.mouseLeave(sub.closest("tr")!);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => button.focus());
    const combined = await screen.findByRole("tooltip");
    expect(screen.getAllByRole("tooltip")).toHaveLength(1);
    expect(combined).toHaveTextContent(longName);
    expect(combined).toHaveTextContent(longSub);
  });

  it("AC2 edge: a rule name that fits shows none", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    fireEvent.mouseOver(leafWith("Arriendo", rulesCard()));
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("AC3: a cut Próximos name shows on row hover and when its link takes keyboard focus", async () => {
    api.report.upcoming.mockResolvedValue(upItems(rule({ name: longName })));
    cut.add(longName);
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const link = await within(card).findByRole("link", { name: longName });
    fireEvent.mouseOver(link.closest("li")!);
    expect(await tip(longName)).toBeInTheDocument();
    fireEvent.mouseLeave(link.closest("li")!);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => link.focus());
    expect(await tip(longName)).toBeInTheDocument();
  });

  it("AC3 edge: a Próximos name that fits shows none", async () => {
    api.report.upcoming.mockResolvedValue(upItems(rule()));
    renderApp("/");
    const card = await screen.findByRole("region", { name: "Próximos" });
    const link = await within(card).findByRole("link", { name: "Arriendo" });
    fireEvent.mouseOver(link);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

// ---------- Design alignment (REQ-1007) ----------

describe("Design P4 — Recurrentes", () => {
  const cut = stubCut();
  const keyboardFocus = (el: HTMLElement) => {
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => el.focus());
  };

  it("DS-16: keyboard focus on a rule lists its cut names, then its hints, in one tooltip", async () => {
    cut.add("Luz");
    await page();
    keyboardFocus(await within(rulesCard()).findByRole("button", { name: "Editar Luz" }));
    const tip = await screen.findByRole("tooltip");
    expect([...tip.querySelectorAll("span.block")].map((s) => s.textContent)).toEqual([
      "Luz",
      "Puede llegar hasta 3 días después",
      "Esperado: $35.000 – $60.000",
    ]);
  });

  it("DS-16: a suggestion's window is explained on hover and from its own buttons", async () => {
    api.recurring.detect.mockResolvedValue([{ ...suggestion("s1", "Netflix"), windowDays: 3 }]);
    await page();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    const create = await screen.findByRole("button", { name: /^Crear regla / });
    const row = create.closest("li")!;
    await explains(within(row).getByText("(+3)", { exact: false }), "Puede llegar hasta 3 días después");
    keyboardFocus(create);
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Puede llegar hasta 3 días después");
  });

  it("DS-26: income has the Banknote icon; HandCoins is Liquidar cuentas'", async () => {
    await page();
    const row = (await within(rulesCard()).findByRole("button", { name: "Editar Sueldo" })).closest("tr")!;
    expect(row.querySelector(".lucide-banknote")).toBeInTheDocument();
    expect(row.querySelector(".lucide-hand-coins")).toBeNull();
  });

  it("SC-12: Cada and Ventana are 4rem wide with their unit beside them; hints are the fields' descriptions", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Luz" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva regla" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva regla" }));
    for (const [label, unit] of [["Cada", "mes"], ["Ventana", "días"]] as const) {
      const input = d.getByLabelText(label);
      expect(input).toHaveClass("w-16");
      expect(input).not.toHaveClass("w-full");
      expect(input.nextElementSibling).toHaveTextContent(unit);
      expect(input).toHaveAccessibleDescription(expect.stringMatching(new RegExp(`^${unit}( |$)`)) as unknown as string);
    }
    fireEvent.change(d.getByLabelText("Frecuencia"), { target: { value: "yearly" } });
    expect(d.getByLabelText("Cada").nextElementSibling?.textContent).toBe("año");
    expect(d.getByLabelText("Ventana")).toHaveAccessibleDescription(/^días Puede llegar hasta/);
  });

  it("DS-30: the unit is singular beside 1 and plural beside anything else, on screen and for a screen reader", async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Luz" });
    fireEvent.click(screen.getByRole("button", { name: "Nueva regla" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva regla" }));
    const says = (label: string, value: string, unit: string) => {
      const input = d.getByLabelText(label);
      fireEvent.change(input, { target: { value } });
      expect(input.nextElementSibling?.textContent).toBe(unit);
      expect(input).toHaveAccessibleDescription(expect.stringMatching(new RegExp(`^${unit}( |$)`)) as unknown as string);
    };
    for (const [freq, one, other] of [["weekly", "semana", "semanas"], ["monthly", "mes", "meses"], ["yearly", "año", "años"]] as const) {
      fireEvent.change(d.getByLabelText("Frecuencia"), { target: { value: freq } });
      says("Cada", "1", one);
      for (const v of ["2", "0", "", "1,5", "x", "1000000"]) says("Cada", v, other);
    }
    says("Ventana", "1", "día");
    for (const v of ["0", "5", "", "-1"]) says("Ventana", v, "días");
  });

  it("DS-13: in both dialogs only the fields scroll, and a refused save's message stays by the buttons", async () => {
    api.recurring.upsert.mockRejectedValue(new ApiError("CONFLICT", "x"));
    await page();
    fireEvent.click(await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" }));
    let dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    const inBody = (el: HTMLElement) => !!el.closest("[data-slot=dialog-body]");
    expect(inBody(within(dialog).getByLabelText("Nombre"))).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    expect(inBody(await within(dialog).findByRole("alert"))).toBe(false);
    expect(inBody(within(dialog).getByRole("button", { name: "Guardar" }))).toBe(false);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    api.recurring.post.mockRejectedValue(new ApiError("CONFLICT", "x"));
    fireEvent.click(within(sinceCard()).getAllByRole("button", { name: /^Registrar / })[0]!);
    dialog = await screen.findByRole("dialog");
    expect(inBody(within(dialog).getByLabelText("Fecha"))).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Registrar" }));
    expect(inBody(await within(dialog).findByRole("alert"))).toBe(false);
    expect(inBody(within(dialog).getByRole("button", { name: "Registrar" }))).toBe(false);
  });

  it("DS-13: Buscar patrones and Descartar take focus from a mouse press and keep it while they run (WebKit)", async () => {
    let answer!: (v: RecurringSuggestionDto[]) => void;
    api.recurring.detect.mockReturnValueOnce(new Promise((r) => (answer = r)));
    await page();
    const detect = screen.getByRole("button", { name: "Buscar patrones" });
    fireEvent.click(detect, { detail: 1 });
    expect(detect).toHaveFocus();
    expect(detect).toHaveAttribute("aria-disabled", "true");
    await act(async () => answer([suggestion("s1", "Netflix"), suggestion("s2", "Spotify")]));

    api.recurring.dismiss.mockReturnValueOnce(new Promise(() => {}));
    const dismiss = (await screen.findAllByRole("button", { name: /^Descartar / }))[0]!;
    fireEvent.click(dismiss, { detail: 1 });
    expect(dismiss).toHaveFocus();
    expect(dismiss).toHaveAttribute("aria-disabled", "true");
    expect(dismiss).not.toBeDisabled();
  });
});

describe("A1 — axe on Recurrentes, the launch banner and Próximos (REQ-908)", () => {
  const loaded = async () => {
    await page();
    await within(rulesCard()).findByRole("button", { name: "Editar Arriendo" });
    await within(sinceCard()).findByText("Arriendo · Gasto fijo");
  };

  it("the page with rules, pending occurrences and suggestions", async () => {
    api.recurring.detect.mockResolvedValue([suggestion("s-1", "SPOTIFY")]);
    await loaded();
    fireEvent.click(screen.getByRole("button", { name: "Buscar patrones" }));
    await screen.findByRole("region", { name: "Sugerencias" });
    await expectNoAxeViolations();
  });

  it("the page with no rules and nothing pending", async () => {
    rules = [];
    pending = [];
    await page();
    await within(rulesCard()).findByText(/Aún no hay reglas/);
    await within(sinceCard()).findByText(/Todo al día/);
    await expectNoAxeViolations();
  });

  it("the Registrar dialog, with a movement to link", async () => {
    api.recurring.candidates.mockResolvedValue([candidate]);
    await loaded();
    fireEvent.click(within(sinceCard()).getAllByRole("button", { name: /^Registrar / })[1]!);
    await within(await screen.findByRole("dialog")).findByLabelText(/ENEL PAGO EN LINEA/);
    await expectNoAxeViolations();
  });

  it("the Omitir question", async () => {
    await loaded();
    fireEvent.click(within(sinceCard()).getAllByRole("button", { name: /^Omitir / })[0]!);
    await screen.findByRole("dialog", { name: "¿Omitir Arriendo del 5 nov?" });
    await expectNoAxeViolations();
  });

  it("a rule's menu, then the Eliminar question", async () => {
    await loaded();
    fireEvent.keyDown(within(rulesCard()).getByRole("button", { name: "Más acciones para Arriendo" }), { key: "ArrowDown" });
    const remove = await screen.findByRole("menuitem", { name: "Eliminar…" });
    // Alone: the open menu hides the page behind it, and its portal sits outside the landmarks.
    await expectNoAxeViolations(screen.getByRole("menu"));
    fireEvent.click(remove);
    await screen.findByRole("dialog", { name: "Eliminar «Arriendo»" });
    await expectNoAxeViolations();
  });

  it("Resumen with the launch banner and Próximos", async () => {
    api.report.upcoming.mockResolvedValue(upItems(rule(), light, salary));
    renderApp("/");
    await screen.findByText(/pendientes desde la última vez/, { selector: "p" });
    await within(await screen.findByRole("region", { name: "Próximos" })).findByText("Luz");
    await expectNoAxeViolations();
  });
});
