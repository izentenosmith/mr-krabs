// REQ-720 (DEC-760, DEC-781), the transaction form and the details of one on a hidden account: each
// saves next to its values the item as it was when it opened. Through the whole App against a
// mocked `api`. Synthetic data.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type TxDetailDto } from "@mr-krabs/api-client";

import { account, renderApp } from "./harness";
import { twoMembers, txPage, txRow } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn() },
  participant: { list: vi.fn() },
  split: { preview: vi.fn() },
  tx: { get: vi.fn(), list: vi.fn(), update: vi.fn(), editDetails: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  rule: { propose: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const shares = ["m-1", "m-2"].map((memberId, i) => ({
  id: `s-${i}`, memberId, participantId: null, participantName: null, amount: money("$22.995"), settledEntryId: null,
}));
const seen: TxDetailDto = {
  id: "t1", kind: "expense", date: "2026-12-20", description: "Mercado Prueba", memo: "con boleta",
  accountId: "a-me", categoryId: "c1", toAccountId: null, amount: money("$45.990"), status: "cleared", deleted: false,
  recurringRuleId: null, installment: null, toAmount: null, payerMemberId: "m-1", attributedMemberId: null, split: null,
  isSettlement: false, reimbursedParticipantId: null, refundReopensDate: false,
  isAccountHidden: false, hiddenAccountMemberId: null, isCounterAccountHidden: false, hiddenCounterAccountMemberId: null,
} as TxDetailDto;
const shared = { ...seen, split: { mode: "equal", shares } } as TxDetailDto;
const hidden = { ...shared, payerMemberId: "m-2", accountId: "", isAccountHidden: true, hiddenAccountMemberId: "m-2" } as TxDetailDto;
const GONE = "No encontramos lo que buscabas. Recarga e intenta de nuevo.";

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockResolvedValue([account("a-me", "Corriente Prueba", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" })]);
  api.category.tree.mockResolvedValue([
    { id: "c1", parentId: null, kind: "expense", name: "Supermercado", icon: null, isArchived: false, sortOrder: 0, children: [] },
  ]);
  api.participant.list.mockResolvedValue([]);
  api.split.preview.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.rule.propose.mockResolvedValue(null);
  api.tx.list.mockResolvedValue(txPage(txRow("t1", "Mercado Prueba")));
  api.tx.update.mockResolvedValue(seen);
  api.tx.editDetails.mockResolvedValue(hidden);
});
afterEach(() => vi.resetAllMocks());

async function openEntry(tx: TxDetailDto) {
  api.tx.get.mockResolvedValue(tx);
  renderApp("/transactions?entryId=t1");
  const d = within(await screen.findByRole("dialog"));
  await d.findByLabelText("Descripción");
  return d;
}
type Dialog = Awaited<ReturnType<typeof openEntry>>;
const type = (d: Dialog, label: string, value: string) => fireEvent.change(d.getByLabelText(label), { target: { value } });
const save = (d: Dialog) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));

it.each([["alone", seen], ["shared", shared]])(
  "criterion 6: an expense %s goes with the values it had when opened, the amount the person changed included",
  async (_, tx) => {
    const d = await openEntry(tx);
    type(d, "Monto", "50.000");
    save(d);
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    const [id, input, opened] = api.tx.update.mock.lastCall!;
    expect(id).toBe("t1");
    expect(input).toMatchObject({ amount: { amount: "50.000", currency: "CLP" }, description: "Mercado Prueba" });
    expect("split" in input).toBe(tx.split !== null);
    expect(opened).toEqual({ ...input, amount: { amount: "$45.990", currency: "CLP" } });
  },
);

it("criterion 11: the details of a hidden account go with the values they had when opened", async () => {
  const d = await openEntry(hidden);
  type(d, "Nota", "sin boleta");
  save(d);
  await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledTimes(1));
  const [input, opened] = api.tx.editDetails.mock.lastCall!;
  expect(input).toEqual({ id: "t1", date: "2026-12-20", description: "Mercado Prueba", memo: "sin boleta", categoryId: "c1" });
  expect(opened).toEqual({ ...input, memo: "con boleta" });
});

it("the details, saved again after their fields were locked and the save refused, go whole and with what they opened with", async () => {
  let refuse!: (error: ApiError) => void;
  api.tx.editDetails.mockReturnValueOnce(new Promise((_, reject) => (refuse = reject)));
  const d = await openEntry(hidden);
  type(d, "Nota", "sin boleta");
  save(d);
  await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledTimes(1));
  expect(d.getByLabelText("Nota")).toHaveAttribute("readonly");
  await act(async () => refuse(new ApiError("INTERNAL", "x")));
  await waitFor(() => expect(d.getByLabelText("Nota")).not.toHaveAttribute("readonly"));
  api.tx.editDetails.mockRejectedValue(new ApiError("INTERNAL", "x"));
  save(d);
  await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledTimes(2));
  const [first, second] = api.tx.editDetails.mock.calls;
  expect(first![1]).toEqual({ ...first![0], memo: "con boleta" });
  expect(second).toEqual(first);
});

it("criterion 11: a draft carried over from the full form goes with what that form opened with, not with the draft or the newer read", async () => {
  const d = await openEntry(shared);
  type(d, "Descripción", "Feria");
  api.tx.update.mockRejectedValue(new ApiError("CONFLICT", "x"));
  api.tx.get.mockResolvedValue({ ...hidden, memo: "nota nueva" });
  save(d);
  await d.findByText(/^No se guardó: ahora solo Pareja Prueba puede cambiar/);
  expect(d.getByLabelText("Descripción")).toHaveValue("Feria");
  save(d);
  await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledTimes(1));
  const [input, opened] = api.tx.editDetails.mock.lastCall!;
  expect(input).toMatchObject({ description: "Feria", memo: "con boleta" });
  expect(opened).toEqual({ ...input, description: "Mercado Prueba" });
});

it.each([["the full form", seen, api.tx.update], ["the details", hidden, api.tx.editDetails]])(
  "criterion 20: a transaction deleted meanwhile is said in %s, which keeps what was typed",
  async (_, tx, command) => {
    const d = await openEntry(tx);
    command.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
    type(d, "Descripción", "Feria");
    save(d);
    expect(await d.findByText(GONE)).toBeInTheDocument();
    expect(d.getByLabelText("Descripción")).toHaveValue("Feria");
    const [input, opened] = tx === seen ? command.mock.lastCall!.slice(1) : command.mock.lastCall!;
    expect(opened).toEqual({ ...input, description: "Mercado Prueba" });
  },
);

it("what it opened with keeps the category and the currency the pickers no longer offer", async () => {
  const d = await openEntry({ ...seen, accountId: "a-gone", categoryId: "c-gone", amount: { ...money("US$9,50"), currency: "USD" } } as TxDetailDto);
  type(d, "Cuenta", "a-me");
  type(d, "Categoría", "c1");
  save(d);
  await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
  const [, input, opened] = api.tx.update.mock.lastCall!;
  expect(input).toMatchObject({ accountId: "a-me", categoryId: "c1", amount: { currency: "CLP" } });
  expect(opened).toMatchObject({ accountId: "a-gone", categoryId: "c-gone", amount: { amount: "US$9,50", currency: "USD" } });
});

it("an untouched split is the same in both when another account changes who pays", async () => {
  api.account.list.mockResolvedValue([
    account("a-me", "Corriente Prueba", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
    account("a-other", "Cuenta Pareja", "checking", "$1", { scope: "personal", ownerMemberId: "m-2" }),
  ]);
  const d = await openEntry(shared);
  type(d, "Cuenta", "a-other");
  save(d);
  await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
  const [, input, opened] = api.tx.update.mock.lastCall!;
  expect(opened).toEqual({ ...input, accountId: "a-me" });
});

it("a category changed meanwhile offers no rule: only one the person chose does", async () => {
  const d = await openEntry(seen);
  api.tx.update.mockResolvedValue({ ...seen, categoryId: "c2" });
  type(d, "Nota", "sin boleta");
  save(d);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(api.rule.propose).not.toHaveBeenCalled();
});
