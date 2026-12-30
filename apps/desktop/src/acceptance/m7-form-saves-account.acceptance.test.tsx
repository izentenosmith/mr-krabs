// REQ-720 (DEC-760, DEC-781), the account form: it saves next to its values the item as it was when
// it opened, so Rust can tell what was edited. Through the whole App against a mocked `api`.
// Synthetic data.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type AccountDto } from "@mr-krabs/api-client";

import { accountsKey } from "@/features/accounts/queries";

import { account, detail, renderApp, testQueryClient, withHousehold } from "./harness";
import { arrives } from "./m7-form-saves-arrives";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), update: vi.fn() },
  category: { tree: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const read = (extra: Partial<AccountDto>) => detail(account("a1", "Corriente Prueba", "checking", "$1", extra), null);
const before = read({ institution: "Banco Uno", numberMask: "1234" });
const newer = read({ institution: "Banco Dos", numberMask: "1234" });
const key = [...accountsKey, "detail", "a1"];

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.account.update.mockResolvedValue({ id: "a1" });
  api.category.tree.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => vi.resetAllMocks());

async function openForm(qc = testQueryClient()) {
  renderApp("/transactions", qc);
  fireEvent.click(await screen.findByRole("button", { name: "Editar Corriente Prueba" }));
  const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
  return { qc, d, name: await d.findByLabelText("Nombre") };
}
type Form = Awaited<ReturnType<typeof openForm>>;
const rename = ({ d, name }: Form) => {
  fireEvent.change(name, { target: { value: "Otro nombre" } });
  fireEvent.click(d.getByRole("button", { name: "Guardar" }));
};
/** What was saved, and that it went with the values the form opened with. */
function expectSavedAsOpened() {
  expect(api.account.update).toHaveBeenCalledTimes(1);
  const [id, input, opened] = api.account.update.mock.lastCall!;
  expect(id).toBe("a1");
  expect(input).toMatchObject({ name: "Otro nombre", institution: "Banco Uno", numberMask: "1234" });
  expect(opened).toEqual({ ...input, name: "Corriente Prueba" });
}

it("criterion 2: drawn from an older read, it sends the item as it was when opened next to what is saved", async () => {
  const qc = testQueryClient();
  qc.setQueryData(key, before);
  api.account.get.mockResolvedValue(newer);
  const form = await openForm(qc);
  await waitFor(() => expect(qc.getQueryData(key)).toEqual(newer));
  rename(form);
  await waitFor(() => expect(api.account.update).toHaveBeenCalled());
  expectSavedAsOpened();
});

it("criterion 2: left open during a new read, it still sends the item as it was when opened", async () => {
  api.account.get.mockResolvedValueOnce(before).mockResolvedValue(newer);
  const form = await openForm();
  await arrives(form.qc);
  expect(form.qc.getQueryData(key)).toEqual(newer);
  rename(form);
  await waitFor(() => expect(api.account.update).toHaveBeenCalled());
  expectSavedAsOpened();
});

it("criterion 24: a new read, failed or not, keeps the open form and its texts, and the save goes with what it opened with", async () => {
  api.account.get
    .mockResolvedValueOnce(before)
    .mockRejectedValueOnce(new ApiError("INTERNAL", "x"))
    .mockResolvedValue(newer);
  const form = await openForm();
  for (const reads of [2, 3]) {
    await arrives(form.qc);
    expect(api.account.get).toHaveBeenCalledTimes(reads);
    expect(form.name).toBeInTheDocument();
    expect(form.name).toHaveValue("Corriente Prueba");
    expect(form.d.getByLabelText("Institución")).toHaveValue("Banco Uno");
    expect(form.d.queryByRole("alert")).toBeNull();
  }
  rename(form);
  await waitFor(() => expect(api.account.update).toHaveBeenCalled());
  expectSavedAsOpened();
});

it("criterion 20: an account deleted meanwhile is said in the form, which keeps what was typed", async () => {
  api.account.get.mockResolvedValue(before);
  api.account.update.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
  const form = await openForm();
  rename(form);
  expect(await form.d.findByText("No encontramos lo que buscabas. Recarga e intenta de nuevo.")).toBeInTheDocument();
  expect(form.name).toHaveValue("Otro nombre");
  expectSavedAsOpened();
});

it("criterion 19: a field typed and put back as it was goes as it was when opened", async () => {
  api.account.get.mockResolvedValueOnce(before).mockResolvedValue(newer);
  const form = await openForm();
  const bank = form.d.getByLabelText("Institución");
  fireEvent.change(bank, { target: { value: "Banco Tres" } });
  await arrives(form.qc);
  fireEvent.change(bank, { target: { value: "Banco Uno" } });
  rename(form);
  await waitFor(() => expect(api.account.update).toHaveBeenCalled());
  expectSavedAsOpened();
});
