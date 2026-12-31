// REQ-720 (DEC-760, DEC-781), the recurring form: it saves next to its values the item as it was when
// it opened. Through the whole App against a mocked `api`. Synthetic data.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type RecurringRuleDto } from "@mr-krabs/api-client";

import { account, renderApp, testQueryClient, withHousehold } from "./harness";
import { twoMembers } from "./m3-fixtures";
import { arrives } from "./m7-form-saves-arrives";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  participant: { list: vi.fn() },
  recurring: { list: vi.fn(), upsert: vi.fn(), sinceLastRun: vi.fn(), detect: vi.fn() },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const exact = (display: string) => ({ mode: "exact" as const, amount: { minor: "7", currency: "CLP", display } });
const rent: RecurringRuleDto = {
  id: "r-1",
  name: "Arriendo",
  kind: "bill",
  template: { type: "expense", accountId: "a1", accountName: "Corriente Prueba", categoryId: "c1", categoryName: "Vivienda" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
  nextDate: "2027-01-05",
  windowDays: 0,
  amount: exact("$650.000"),
  currency: "CLP",
  description: "Pago Prueba",
  lastPaid: null,
  split: null,
};

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockResolvedValue([
    { id: "c1", parentId: null, kind: "expense", name: "Vivienda", icon: null, isArchived: false, sortOrder: 0, children: [] },
  ]);
  api.recurring.list.mockResolvedValue([rent]);
  api.recurring.upsert.mockResolvedValue(rent);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.recurring.detect.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => vi.resetAllMocks());

/** Opens the form, lets the partner's change arrive, and saves only a new name. */
async function renameWhileItChanges() {
  const qc = testQueryClient();
  renderApp("/recurring", qc);
  fireEvent.click(await screen.findByRole("button", { name: "Editar Arriendo" }));
  const d = within(await screen.findByRole("dialog", { name: "Editar regla" }));
  api.recurring.list.mockResolvedValue([{ ...rent, amount: exact("$700.000"), recurrence: { freq: "monthly", interval: 2, monthDay: 5 } }]);
  await arrives(qc);
  expect(d.getByLabelText("Monto")).toHaveValue("$650.000");
  fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Arriendo casa" } });
  fireEvent.click(d.getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalledTimes(1));
}
function expectSavedAsOpened() {
  const [input, opened] = api.recurring.upsert.mock.lastCall!;
  expect(input).toMatchObject({ id: "r-1", name: "Arriendo casa", amount: { mode: "exact", amount: { amount: "$650.000", currency: "CLP" } } });
  expect(opened).toEqual({ ...input, name: "Arriendo" });
}

it("criterion 12: left open while the partner's change arrives, it goes with the values it had when opened", async () => {
  await renameWhileItChanges();
  expectSavedAsOpened();
});

it("criterion 20: a rule deleted meanwhile closes the form and says so", async () => {
  api.recurring.upsert.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
  await renameWhileItChanges();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(await screen.findByText("Esta regla ya no existe.")).toBeInTheDocument();
  expectSavedAsOpened();
});

it("a shared rule's untouched split goes as it opened, and one turned off is only in what it opened with", async () => {
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.participant.list.mockResolvedValue([]);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" })]);
  const parts = [["m-1", "60"], ["m-2", "40"]].map(([memberId, weightText]) => ({ memberId, participantId: null, participantName: null, weightText }));
  api.recurring.list.mockResolvedValue([{ ...rent, split: { mode: "percent", parts } } as unknown as RecurringRuleDto]);
  api.recurring.upsert.mockRejectedValue(new ApiError("INTERNAL", "x"));
  renderApp("/recurring", testQueryClient());
  fireEvent.click(await screen.findByRole("button", { name: "Editar Arriendo" }));
  const d = within(await screen.findByRole("dialog", { name: "Editar regla" }));
  const share = await d.findByRole("switch", { name: "Compartir" });
  const save = d.getByRole("button", { name: "Guardar" });
  fireEvent.click(save);
  await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalledTimes(1));
  const [input, opened] = api.recurring.upsert.mock.lastCall!;
  expect(input.split).toEqual({ mode: "percent", parts: [{ memberId: "m-1", value: "60" }, { memberId: "m-2", value: "40" }] });
  expect(opened).toEqual(input);
  await waitFor(() => expect(save).not.toHaveAttribute("aria-busy"));
  fireEvent.click(share);
  fireEvent.click(save);
  await waitFor(() => expect(api.recurring.upsert).toHaveBeenCalledTimes(2));
  expect(api.recurring.upsert.mock.lastCall![0]).not.toHaveProperty("split");
  expect(api.recurring.upsert.mock.lastCall![1]).toEqual(opened);
});
