// Acceptance tests for M3 R1 (recurring shares, REQ-216): the Recurrentes rule editor's
// Compartir / Partes region (U2's split editor, two modes, weights only) and the Registrar
// line of a shared rule (DEC-263), one per criterion of the worktree's `.workflow/brief.md`
// (specs: pages/recurring.md "M3"). Through the whole App at /recurring against a mocked
// `api`; Rust's `display` / `weightText` strings are shown and sent back verbatim.
import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import {
  ApiError,
  type AccountDto,
  type BootstrapDto,
  type MemberDto,
  type MoneyDto,
  type OccurrenceDto,
  type ParticipantDto,
  type RecurringRuleDto,
  type RecurringRuleInput,
  type RuleSplitDto,
} from "@mr-krabs/api-client";

import { launchBanner } from "@/features/recurring/bannerState";
import { leafWith, stubCut } from "@/test/cutText";
import { expectNoAxeViolations } from "@/test/axe";
import { inEnglish } from "@/test/inEnglish";
import { percent } from "@/test/percent";

import { account, afterTurns, renderApp } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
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
  split: { preview: vi.fn() },
  participant: { list: vi.fn(), rename: vi.fn() },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const money = (display: string): MoneyDto => ({ minor: "1", currency: "CLP", display });
const NA = () => new ApiError("NOT_IMPLEMENTED", "stub");

const ana: MemberDto = { id: "m-1", displayName: "Ana Prueba", color: "member_a" };
const pedro: MemberDto = { id: "m-2", displayName: "Pedro Prueba", color: "member_b" };
const boot = (members: MemberDto[]): BootstrapDto => ({
  household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
  members,
  me: members[0] ?? null,
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 3,
});

const personal = (owner: string): Partial<AccountDto> => ({ scope: "personal", ownerMemberId: owner, visibility: "shared_full" });
const anaCard = account("pa", "Visa Ana", "credit_card", "$1", personal("m-1"));
const pedroAccount = account("pp", "Cuenta Pedro", "checking", "$1", personal("m-2"));
const homeAccount = account("hh", "Corriente Hogar", "checking", "$1");

const javiera: ParticipantDto = { id: "p-1", name: "Javiera Prueba", inUse: true };

const tree = (kind: "expense" | "income") =>
  kind === "expense"
    ? [{ id: "cat-house", name: "Vivienda", kind, parentId: null, sortOrder: 0, isArchived: false, isSystem: false, children: [] }]
    : [{ id: "cat-salary", name: "Sueldo", kind, parentId: null, sortOrder: 0, isArchived: false, isSystem: false, children: [] }];

const percentSplit: RuleSplitDto = {
  mode: "percent",
  parts: [
    { memberId: "m-1", participantId: null, participantName: null, weight: percent(3333, "33,3 %"), weightText: "33,33" },
    { memberId: "m-2", participantId: null, participantName: null, weight: percent(6667, "66,7 %"), weightText: "66,67" },
  ],
};
const equalSplit: RuleSplitDto = {
  mode: "equal",
  parts: [
    { memberId: "m-1", participantId: null, participantName: null, weight: percent(3334, "33,3 %"), weightText: "33,34" },
    { memberId: "m-2", participantId: null, participantName: null, weight: percent(3333, "33,3 %"), weightText: "33,33" },
    { memberId: null, participantId: "p-1", participantName: "Javiera Prueba", weight: percent(3333, "33,3 %"), weightText: "33,33" },
  ],
};

function rule(over: Partial<RecurringRuleDto> = {}): RecurringRuleDto {
  return {
    id: "r-rent",
    name: "Arriendo",
    kind: "bill",
    template: { type: "expense", accountId: "pa", accountName: "Visa Ana", categoryId: "cat-house", categoryName: "Vivienda" },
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
const sharedRent = rule({ split: percentSplit });
const sharedWater = rule({ id: "r-water", name: "Agua", nextDate: "2026-11-20", split: equalSplit });
const unsharedLight = rule({ id: "r-light", name: "Luz", nextDate: "2026-11-12" });

function occ(r: RecurringRuleDto): OccurrenceDto {
  return {
    ruleId: r.id,
    ruleName: r.name,
    kind: r.kind,
    date: r.nextDate,
    windowEnd: r.nextDate,
    currency: "CLP",
    expected: r.amount,
    overdue: false,
    actionable: true,
    ruleNextDate: r.nextDate,
  };
}

let rules: RecurringRuleDto[];
let pending: OccurrenceDto[];

beforeEach(() => {
  launchBanner.reset();
  rules = [sharedRent, sharedWater, unsharedLight];
  pending = rules.map(occ);
  api.app.bootstrap.mockResolvedValue(boot([ana, pedro]));
  api.account.list.mockResolvedValue([anaCard, pedroAccount, homeAccount]);
  api.category.tree.mockImplementation(({ kind }: { kind: "expense" | "income" }) => Promise.resolve(tree(kind)));
  api.recurring.list.mockImplementation(() => Promise.resolve([...rules]));
  api.recurring.sinceLastRun.mockImplementation(() => Promise.resolve([...pending]));
  api.recurring.candidates.mockResolvedValue([]);
  api.recurring.detect.mockResolvedValue([]);
  api.recurring.upsert.mockImplementation((input: RecurringRuleInput) => {
    const saved = rule({ id: input.id ?? "r-new", name: input.name, split: input.split ? percentSplit : null });
    rules = [...rules.filter((r) => r.id !== saved.id), saved];
    return Promise.resolve(saved);
  });
  api.recurring.post.mockImplementation(({ ruleId }: { ruleId: string }) => {
    pending = pending.filter((o) => o.ruleId !== ruleId);
    return Promise.resolve({});
  });
  api.participant.list.mockResolvedValue([javiera]);
  api.split.preview.mockRejectedValue(new Error("a rule never previews weights"));
  api.report.cashFlow.mockRejectedValue(NA());
  api.report.spending.mockRejectedValue(NA());
  api.report.upcoming.mockRejectedValue(NA());
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

// ---------- helpers ----------

const page = async () => {
  renderApp("/recurring");
  await screen.findByRole("heading", { level: 2, name: "Recurrentes" });
  await afterTurns(() => screen.getByRole("button", { name: "Editar Arriendo" }));
};

/** Opens Nueva regla and fills a bill on `accountId` (Vivienda). */
async function newBill(accountId = "pa") {
  fireEvent.click(screen.getByRole("button", { name: "Nueva regla" }));
  const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
  fireEvent.change(within(dialog).getByLabelText("Nombre"), { target: { value: "Gas" } });
  await afterTurns(() => within(dialog).getByRole("option", { name: "Vivienda" }));
  fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: accountId } });
  fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-house" } });
  fireEvent.change(within(dialog).getByLabelText("Próxima fecha"), { target: { value: "2026-12-10" } });
  fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "30.000" } });
  return dialog;
}
const shareSwitch = (dialog: HTMLElement) => within(dialog).queryByRole("switch", { name: "Compartir" });
/** Turns Compartir on; fails on the assertion when the switch is missing. */
function turnOnShare(dialog: HTMLElement) {
  const sw = shareSwitch(dialog);
  expect(sw, "Compartir switch").toBeInTheDocument();
  fireEvent.click(sw!);
}
const parts = (dialog: HTMLElement) => within(dialog).getByRole("group", { name: "Partes" });
const personRow = (dialog: HTMLElement, name: string) => within(parts(dialog)).getByRole("group", { name });
const save = (dialog: HTMLElement) => fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
const sentInput = () => api.recurring.upsert.mock.calls.at(-1)![0] as RecurringRuleInput;

async function openEditor(name: string) {
  fireEvent.click(screen.getByRole("button", { name: `Editar ${name}` }));
  return screen.findByRole("dialog", { name: "Editar regla" });
}

// ---------- criteria ----------

describe("AC15 (UI tracer): Compartir in the rule editor, weights only", () => {
  it("shows two modes, no amounts, no remainder, the weights note, and sends the typed percentages", async () => {
    await page();
    const dialog = await newBill();
    turnOnShare(dialog);
    const region = parts(dialog);
    expect(within(region).getByRole("radio", { name: "Partes iguales" })).toBeInTheDocument();
    expect(within(region).getByRole("radio", { name: "Porcentaje" })).toBeInTheDocument();
    expect(within(region).queryByRole("radio", { name: "Montos fijos" })).not.toBeInTheDocument();
    expect(within(dialog).getByText("Cada ocurrencia se reparte con estos pesos.")).toBeInTheDocument();
    // No remainder line and no amount column: nothing is computed before save.
    expect(within(region).queryByRole("status")).not.toBeInTheDocument();
    expect(within(region).queryByText("—")).not.toBeInTheDocument();

    fireEvent.click(within(region).getByRole("radio", { name: "Porcentaje" }));
    fireEvent.change(within(personRow(dialog, "Ana Prueba")).getByRole("textbox", { name: /^Porcentaje de / }), {
      target: { value: "60" },
    });
    fireEvent.change(within(personRow(dialog, "Pedro Prueba")).getByRole("textbox", { name: /^Porcentaje de / }), {
      target: { value: "40" },
    });
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split).toEqual({
      mode: "percent",
      parts: [
        { memberId: "m-1", value: "60" },
        { memberId: "m-2", value: "40" },
      ],
    });
    expect(api.split.preview).not.toHaveBeenCalled();
  });

  it("Partes iguales sends the checked members and a friend typed by name", async () => {
    await page();
    const dialog = await newBill();
    turnOnShare(dialog);
    fireEvent.click(within(parts(dialog)).getByRole("button", { name: "Agregar a alguien" }));
    const name = await afterTurns(() => within(parts(dialog)).getByRole("combobox", { name: "Nombre" }));
    fireEvent.change(name, { target: { value: "Carla Prueba" } });
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split).toEqual({
      mode: "equal",
      parts: [{ memberId: "m-1" }, { memberId: "m-2" }, { newParticipantName: "Carla Prueba" }],
    });
  });
});

describe("AC16: a saved split round-trips through the editor", () => {
  it("Porcentaje reopens with Rust's weightText and saves it back unchanged", async () => {
    await page();
    const dialog = await openEditor("Arriendo");
    expect(shareSwitch(dialog)).toHaveAttribute("aria-checked", "true");
    expect(within(parts(dialog)).getByRole("radio", { name: "Porcentaje" })).toHaveAttribute("aria-checked", "true");
    expect(within(personRow(dialog, "Ana Prueba")).getByRole("textbox", { name: /^Porcentaje de / })).toHaveValue("33,33");
    expect(within(personRow(dialog, "Pedro Prueba")).getByRole("textbox", { name: /^Porcentaje de / })).toHaveValue("66,67");
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split).toEqual({
      mode: "percent",
      parts: [
        { memberId: "m-1", value: "33,33" },
        { memberId: "m-2", value: "66,67" },
      ],
    });
  });

  it("Partes iguales reopens with members checked and stored friends as rows", async () => {
    await page();
    const dialog = await openEditor("Agua");
    expect(within(parts(dialog)).getByRole("radio", { name: "Partes iguales" })).toHaveAttribute("aria-checked", "true");
    expect(within(personRow(dialog, "Ana Prueba")).getByRole("checkbox", { name: /^Participa: / })).toBeChecked();
    expect(within(personRow(dialog, "Pedro Prueba")).getByRole("checkbox", { name: /^Participa: / })).toBeChecked();
    expect(within(parts(dialog)).getByRole("combobox", { name: "Nombre" })).toHaveValue("Javiera Prueba");
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split).toEqual({
      mode: "equal",
      parts: [{ memberId: "m-1" }, { memberId: "m-2" }, { participantId: "p-1" }],
    });
  });
});

describe("AC17: Compartir only where a rule can be shared", () => {
  it("is absent for income and transfer rules and for a household account; leaving sends no split", async () => {
    await page();
    const dialog = await newBill();
    expect(shareSwitch(dialog)).toBeInTheDocument();
    turnOnShare(dialog);
    // Contrast: on a personal account the switch is there; on Hogar it is not.
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "hh" } });
    expect(shareSwitch(dialog)).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("group", { name: "Partes" })).not.toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "pa" } });
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "income" } });
    expect(shareSwitch(dialog)).not.toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "transfer" } });
    expect(shareSwitch(dialog)).not.toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Tipo"), { target: { value: "bill" } });
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "hh" } });
    await afterTurns(() => within(dialog).getByRole("option", { name: "Vivienda" }));
    fireEvent.change(within(dialog).getByLabelText("Categoría"), { target: { value: "cat-house" } });
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split ?? null).toBeNull();
  });

  it("with one member shows my row and Agregar a alguien (a friend split, transactions.md)", async () => {
    api.app.bootstrap.mockResolvedValue(boot([ana]));
    await page();
    const dialog = await newBill();
    turnOnShare(dialog);
    expect(personRow(dialog, "Ana Prueba")).toBeInTheDocument();
    expect(within(parts(dialog)).queryByRole("group", { name: "Pedro Prueba" })).not.toBeInTheDocument();
    expect(within(parts(dialog)).getByRole("button", { name: "Agregar a alguien" })).toBeInTheDocument();
    // R1 F20: and it saves me plus the friend.
    fireEvent.click(within(parts(dialog)).getByRole("button", { name: "Agregar a alguien" }));
    const name = await afterTurns(() => within(parts(dialog)).getByRole("combobox", { name: "Nombre" }));
    fireEvent.change(name, { target: { value: "Carla Prueba" } });
    save(dialog);
    await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalled());
    expect(sentInput().split).toEqual({
      mode: "equal",
      parts: [{ memberId: "m-1" }, { newParticipantName: "Carla Prueba" }],
    });
  });
});

describe("AC18: refusals land where pages/transactions.md puts them", () => {
  it("a per-part refusal shows under its row, with focus on its input", async () => {
    await page();
    const dialog = await openEditor("Arriendo");
    api.recurring.upsert.mockRejectedValueOnce(
      new ApiError("VALIDATION", "refused", { "split.parts.1": "errors.field.invalidPercent" }),
    );
    save(dialog);
    const input = within(personRow(dialog, "Pedro Prueba")).getByRole("textbox", { name: /^Porcentaje de / });
    await waitFor(() => expect(input).toHaveFocus());
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(within(personRow(dialog, "Ana Prueba")).getByRole("textbox", { name: /^Porcentaje de / })).not.toHaveAttribute(
      "aria-invalid",
    );
  });

  it("percentages that do not sum to 100 read the form-level message, focus on Guardar", async () => {
    await page();
    const dialog = await openEditor("Arriendo");
    api.recurring.upsert.mockRejectedValueOnce(
      new ApiError("VALIDATION", "refused", { split: "errors.field.percentNotHundred" }),
    );
    // Focus is on Guardar when it is pressed (a keyboard press, or a browser that focuses on click).
    within(dialog).getByRole("button", { name: "Guardar" }).focus();
    save(dialog);
    await afterTurns(() => within(dialog).getByText("Los porcentajes deben sumar 100 %."));
    expect(within(dialog).getByRole("button", { name: "Guardar" })).toHaveFocus();
  });
});

describe("AC20 (DEC-263): Registrar a shared rule shows its weights", () => {
  it("one read-only line with each person's weight; an unshared rule has none", async () => {
    await page();
    const card = screen.getByRole("region", { name: "Desde la última vez" });
    await afterTurns(() => within(card).getByText("Arriendo · Gasto fijo"));
    fireEvent.click(within(card).getAllByRole("button", { name: /^Registrar / })[0]!);
    const dialog = await screen.findByRole("dialog", { name: /Registrar Arriendo/ });
    const line = within(dialog).getByText(/Se reparte:/).closest("p")!;
    expect(line).toHaveTextContent("Se reparte:");
    expect(line).toHaveTextContent("Ana Prueba 33,3 %");
    expect(line).toHaveTextContent("Pedro Prueba 66,7 %");
    await inEnglish(() => {
      expect(line).toHaveTextContent("Ana Prueba 33.3%");
      expect(line).toHaveTextContent("Pedro Prueba 66.7%");
    });
    expect(line).not.toHaveTextContent("$");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    const light = within(card).getByText("Luz · Gasto fijo").closest("li")!;
    fireEvent.click(within(light).getByRole("button", { name: /^Registrar / }));
    const other = await screen.findByRole("dialog", { name: /Registrar Luz/ });
    expect(within(other).queryByText(/Se reparte:/)).not.toBeInTheDocument();
  });
});

describe("AC20 (DEC-247): friends, member dots and cut names on the weights line", () => {
  const cut = stubCut();

  it("names a friend, marks members with their dot, and shows a cut name in a tooltip", async () => {
    cut.add("Javiera Prueba");
    await page();
    const card = screen.getByRole("region", { name: "Desde la última vez" });
    const water = (await afterTurns(() => within(card).getByText("Agua · Gasto fijo"))).closest("li")!;
    fireEvent.click(within(water).getByRole("button", { name: /^Registrar / }));
    const dialog = await screen.findByRole("dialog", { name: /Registrar Agua/ });
    const line = within(dialog).getByText(/Se reparte:/).closest("p")!;
    expect(line).toHaveTextContent("Javiera Prueba 33,3 %");
    expect(line.querySelectorAll("span[aria-hidden].rounded-full")).toHaveLength(2);
    fireEvent.mouseOver(leafWith("Javiera Prueba", line));
    expect(await screen.findByRole("tooltip", { name: "Javiera Prueba" })).toBeInTheDocument();
  });
});

describe("AC21: axe with Compartir on, in both modes", () => {
  it("has no violations in Partes iguales and in Porcentaje", async () => {
    await page();
    const dialog = await openEditor("Agua");
    await expectNoAxeViolations(dialog);
    fireEvent.click(within(parts(dialog)).getByRole("radio", { name: "Porcentaje" }));
    await expectNoAxeViolations(dialog);
  });
});

describe("Journey: create a shared rule and reopen it", () => {
  it("saves the typed weights and reopens with them", async () => {
    await page();
    const dialog = await newBill();
    turnOnShare(dialog);
    fireEvent.click(within(parts(dialog)).getByRole("radio", { name: "Porcentaje" }));
    fireEvent.change(within(personRow(dialog, "Ana Prueba")).getByRole("textbox", { name: /^Porcentaje de / }), {
      target: { value: "33,33" },
    });
    fireEvent.change(within(personRow(dialog, "Pedro Prueba")).getByRole("textbox", { name: /^Porcentaje de / }), {
      target: { value: "66,67" },
    });
    save(dialog);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    // R1 F5: what was sent, not only what the fake answers.
    expect(sentInput().split).toEqual({
      mode: "percent",
      parts: [
        { memberId: "m-1", value: "33,33" },
        { memberId: "m-2", value: "66,67" },
      ],
    });
    const reopened = await openEditor("Gas");
    expect(within(personRow(reopened, "Pedro Prueba")).getByRole("textbox", { name: /^Porcentaje de / })).toHaveValue("66,67");
    fireEvent.click(within(reopened).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});
