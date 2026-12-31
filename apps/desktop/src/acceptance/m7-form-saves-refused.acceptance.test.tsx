// REQ-720 (DEC-760, M9/DEC-967), a refused save of a form that sends what it opened with: Rust judges
// the item as it is now, so it may refuse a field the person didn't edit, or one that isn't on screen.
// Through the whole App against a mocked `api`. Synthetic data.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type RecurringRuleDto, type TxDetailDto } from "@mr-krabs/api-client";

import { account, detail, renderApp, testQueryClient, withHousehold } from "./harness";
import { txPage, txRow } from "./m3-fixtures";
import { arrives } from "./m7-form-saves-arrives";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), update: vi.fn() },
  category: { tree: vi.fn() },
  participant: { list: vi.fn() },
  split: { preview: vi.fn() },
  tx: { get: vi.fn(), list: vi.fn(), update: vi.fn() },
  recurring: { list: vi.fn(), upsert: vi.fn(), sinceLastRun: vi.fn(), detect: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const summary = account("a1", "Corriente Prueba", "checking", "$1", { institution: "Banco Uno", numberMask: "1234" });
const entry = {
  id: "t1", kind: "expense", date: "2026-12-20", description: "Mercado Prueba", memo: "con boleta",
  accountId: "a1", categoryId: "c1", toAccountId: null, amount: money("$45.990"), status: "cleared", deleted: false,
  recurringRuleId: null, installment: null, toAmount: null, payerMemberId: null, attributedMemberId: null, split: null,
  isSettlement: false, reimbursedParticipantId: null, refundReopensDate: false,
  isAccountHidden: false, hiddenAccountMemberId: null, isCounterAccountHidden: false, hiddenCounterAccountMemberId: null,
} as TxDetailDto;
const rent: RecurringRuleDto = {
  id: "r-1", name: "Arriendo", kind: "bill",
  template: { type: "expense", accountId: "a1", accountName: "Corriente Prueba", categoryId: "c1", categoryName: "Vivienda" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
  nextDate: "2027-01-05", windowDays: 0, amount: { mode: "exact", amount: money("$650.000") }, currency: "CLP",
  description: "Pago Prueba", lastPaid: null, split: null,
};

const scrolled = vi.fn();
const original = Element.prototype.scrollIntoView;
beforeEach(() => {
  Element.prototype.scrollIntoView = scrolled;
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.account.list.mockResolvedValue([summary]);
  api.account.get.mockResolvedValue(detail(summary, null));
  api.category.tree.mockResolvedValue([
    { id: "c1", parentId: null, kind: "expense", name: "Vivienda", icon: null, isArchived: false, sortOrder: 0, children: [] },
  ]);
  api.participant.list.mockResolvedValue([]);
  api.split.preview.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.tx.list.mockResolvedValue(txPage(txRow("t1", "Mercado Prueba")));
  api.tx.get.mockResolvedValue(entry);
  api.recurring.list.mockResolvedValue([rent]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.recurring.detect.mockResolvedValue([]);
});
afterEach(() => {
  vi.resetAllMocks();
  Element.prototype.scrollIntoView = original;
});

interface Form {
  path: string;
  /** Opens it, where the path alone doesn't. */
  open?: string;
  command: ReturnType<typeof vi.fn>;
  /** The field the person edits: its label, its key in the input and the text it opened with. */
  edits: [label: string, key: string, before: string];
  /** Another person's change arrives while it is open. */
  changes: () => void;
  /** An untouched field on screen that Rust refuses: its wire path, label and text. */
  refuses: [path: string, label: string, text: string];
  /** One that comes after it in the form. */
  after: string;
  /** A field of the item as it is now that this form doesn't show. */
  notShown: string;
}
const FORMS: Record<string, Form> = {
  account: {
    path: "/transactions",
    open: "Editar Corriente Prueba",
    command: api.account.update,
    edits: ["Nombre", "name", "Corriente Prueba"],
    changes: () => api.account.get.mockResolvedValue(detail({ ...summary, account: { ...summary.account, institution: "Banco Dos" } }, null)),
    refuses: ["institution", "Institución", "Banco Uno"],
    after: "numberMask",
    notShown: "statementDay",
  },
  transaction: {
    path: "/transactions?entryId=t1",
    command: api.tx.update,
    edits: ["Nota", "memo", "con boleta"],
    changes: () => api.tx.get.mockResolvedValue({ ...entry, description: "Feria Prueba" }),
    refuses: ["description", "Descripción", "Mercado Prueba"],
    after: "memo",
    notShown: "toAccountId",
  },
  recurring: {
    path: "/recurring",
    open: "Editar Arriendo",
    command: api.recurring.upsert,
    edits: ["Nombre", "name", "Arriendo"],
    changes: () => api.recurring.list.mockResolvedValue([{ ...rent, amount: { mode: "exact", amount: money("$700.000") } }]),
    refuses: ["description", "Descripción", "Pago Prueba"],
    after: "windowDays",
    notShown: "amount.min",
  },
};
const names = Object.keys(FORMS);

const invalid = (...paths: string[]) =>
  new ApiError("VALIDATION", "x", Object.fromEntries(paths.map((p) => [p, "errors.field.unknown"])));

/** Opens it, lets the other person's change arrive and types in one field. */
async function edit(form: Form) {
  const qc = testQueryClient();
  renderApp(form.path, qc);
  if (form.open) fireEvent.click(await screen.findByRole("button", { name: form.open }));
  const d = within(await screen.findByRole("dialog"));
  const edited = await d.findByLabelText(form.edits[0]);
  form.changes();
  await arrives(qc);
  fireEvent.change(edited, { target: { value: "Otro texto" } });
  return { d, edited, save: d.getByRole("button", { name: "Guardar" }) };
}
const press = (button: HTMLElement) => {
  act(() => button.focus());
  fireEvent.click(button);
};
/** The refused save went with the values the form opened with. */
function expectSentAsOpened({ command, edits: [, key, before] }: Form) {
  expect(command).toHaveBeenCalledTimes(1);
  // A recurring item's id goes inside its input.
  const [input, opened] = command.mock.lastCall!.slice(command === api.recurring.upsert ? 0 : 1);
  expect(opened).toEqual({ ...input, [key]: before });
}

it.each(names)("criterion 21: %s, an untouched field Rust refuses shows its message, takes focus and keeps the value it opened with", async (name) => {
  const form = FORMS[name]!;
  const [path, label, text] = form.refuses;
  const { d, edited, save } = await edit(form);
  // The later one first: focus follows the form's order, not the answer's.
  form.command.mockRejectedValue(invalid(form.after, path));
  press(save);
  const field = d.getByLabelText(label);
  await waitFor(() => expect(field).toHaveFocus());
  expect(field).toBeInvalid();
  expect(field).toHaveAccessibleDescription(/Revisa este campo/);
  expect(scrolled.mock.contexts).toContain(field.closest("[data-field]"));
  expect(field).toHaveValue(text);
  expect(edited).toHaveValue("Otro texto");
  expectSentAsOpened(form);
});

it.each(names)("criterion 22: %s, a refused field that isn't on screen is said by the general message and focus stays", async (name) => {
  const form = FORMS[name]!;
  const { d, edited, save } = await edit(form);
  form.command.mockRejectedValue(invalid(form.notShown));
  press(save);
  expect(await d.findByRole("alert")).toHaveTextContent("Revisa los datos ingresados.");
  expect(save).toHaveFocus();
  expect(edited).toHaveValue("Otro texto");
  expectSentAsOpened(form);
});

it("criterion 23: an account's CONFLICT leaves focus on Guardar, also when it was saved with Enter", async () => {
  const form = FORMS.account!;
  const { d, edited, save } = await edit(form);
  form.command.mockRejectedValue(new ApiError("CONFLICT", "x"));
  act(() => edited.focus());
  fireEvent.submit(edited.closest("form")!);
  expect(await d.findByRole("alert")).toHaveTextContent("Esto entra en conflicto con datos existentes.");
  await waitFor(() => expect(save).toHaveFocus());
  expect(edited).toHaveValue("Otro texto");
  expectSentAsOpened(form);
});

it.each(names)("criterion 23: %s, focus moved while Rust answered stays where the person put it", async (name) => {
  const form = FORMS[name]!;
  const { d, edited, save } = await edit(form);
  let refuse!: (error: ApiError) => void;
  form.command.mockReturnValue(new Promise((_, reject) => (refuse = reject)));
  press(save);
  await waitFor(() => expect(form.command).toHaveBeenCalled());
  act(() => edited.focus());
  await act(async () => refuse(invalid(form.refuses[0])));
  const field = d.getByLabelText(form.refuses[1]);
  await waitFor(() => expect(field).toBeInvalid());
  expect(edited).toHaveFocus();
  expectSentAsOpened(form);
});

it.each(names)("%s, saved again after its fields were locked and the save refused, it goes whole and with what it opened with", async (name) => {
  const form = FORMS[name]!;
  const { edited, save } = await edit(form);
  let refuse!: (error: ApiError) => void;
  form.command.mockReturnValueOnce(new Promise((_, reject) => (refuse = reject)));
  press(save);
  await waitFor(() => expect(form.command).toHaveBeenCalled());
  expect(edited).toHaveAttribute("readonly");
  expectSentAsOpened(form);
  await act(async () => refuse(new ApiError("INTERNAL", "x")));
  await waitFor(() => expect(edited).not.toHaveAttribute("readonly"));
  form.command.mockRejectedValue(new ApiError("INTERNAL", "x"));
  press(save);
  await waitFor(() => expect(form.command).toHaveBeenCalledTimes(2));
  expect(form.command.mock.calls[1]).toEqual(form.command.mock.calls[0]);
});
