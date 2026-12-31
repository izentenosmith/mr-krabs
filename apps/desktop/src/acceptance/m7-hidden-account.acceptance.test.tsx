// M7 slice 2 acceptance: an account this Mac doesn't have, on screen (REQ-704, REQ-705; MASTER
// §5.5 "An account the viewer can't see", DEC-713, DEC-715). Through the whole App against a
// mocked `api`. Synthetic data.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type CardSummaryDto, type ReceivableDto, type SettleUpDto, type TxDetailDto, type TxRowDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { account, renderApp } from "./harness";
import { twoMembers, txPage, txRow } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn() },
  card: { summary: vi.fn() },
  participant: { list: vi.fn() },
  split: { preview: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), editDetails: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  settleUp: { summary: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const ME = "m-1"; // Persona Prueba
const PARTNER = "m-2"; // Pareja Prueba
const LABEL = "Cuenta de Pareja Prueba";
const money = (display: string) => ({ minor: "7", currency: "CLP", display });

// The marks of a side whose account is the partner's and isn't on this Mac.
const visible = { isAccountHidden: false, hiddenAccountMemberId: null, isCounterAccountHidden: false, hiddenCounterAccountMemberId: null };
const hiddenAccount: object = { ...visible, isAccountHidden: true, hiddenAccountMemberId: PARTNER, accountId: "" };
const hiddenCounter: object = { ...visible, isCounterAccountHidden: true, hiddenCounterAccountMemberId: PARTNER };
const hiddenBoth: object = { ...hiddenAccount, isCounterAccountHidden: true, hiddenCounterAccountMemberId: PARTNER };

const shares = [
  { id: "s-1", memberId: ME, participantId: null, participantName: null, amount: money("$22.995"), settledEntryId: null },
  { id: "s-2", memberId: PARTNER, participantId: null, participantName: null, amount: money("$22.995"), settledEntryId: null },
];
const row = (id: string, description: string, ...extra: object[]) => txRow(id, description, Object.assign({}, visible, ...extra) as Partial<TxRowDto>);
const detail = (id: string, description: string, ...extra: object[]) =>
  Object.assign(
    {
      id,
      kind: "expense",
      date: "2026-12-20",
      description,
      memo: "",
      accountId: "a-me",
      categoryId: "c1",
      toAccountId: null,
      amount: money("$45.990"),
      status: "cleared",
      deleted: false,
      recurringRuleId: null,
      installment: null,
      toAmount: null,
      payerMemberId: null,
      attributedMemberId: null,
      split: null,
      isSettlement: false,
      reimbursedParticipantId: null,
      refundReopensDate: false,
    },
    visible,
    ...extra,
  ) as TxDetailDto;

const transfer = { kind: "transfer", categoryId: null };
const sharedDetail = detail("sh1", "Supermercado Prueba", { payerMemberId: PARTNER, split: { mode: "equal", shares } }, hiddenAccount);
const settlementDetail = detail("st1", "Pago Prueba", transfer, { isSettlement: true }, hiddenCounter);
const reimbursementDetail = detail("rb1", "Reembolso Prueba", transfer, { reimbursedParticipantId: "p-1" }, hiddenBoth);
const cuotasDetail = detail(
  "cu1",
  "Refrigerador Prueba",
  {
    payerMemberId: PARTNER,
    split: { mode: "equal", shares },
    installment: {
      id: "pl1",
      price: money("$45.000"),
      installments: 1,
      installmentAmount: money("$45.990"),
      total: money("$45.990"),
      interest: money("$990"),
      interestCategoryId: "c1",
      interestRate: null,
      budgetMode: "per_installment",
      firstDueMonth: "2027-01",
      schedule: [{ number: 1, dueMonth: "2027-01", amount: money("$45.990") }],
    },
  },
  hiddenAccount,
);
const ownDetail = detail("ex1", "Café Prueba");
let details: Record<string, TxDetailDto>;

const rowOf = (name: RegExp) => screen.findByRole("row", { name });
async function openEntry(id: string) {
  renderApp(`/transactions?entryId=${id}`);
  return within(await screen.findByRole("dialog"));
}

beforeEach(() => {
  toast.dismiss();
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  details = { sh1: sharedDetail, st1: settlementDetail, rb1: reimbursementDetail, cu1: cuotasDetail, ex1: ownDetail };
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockResolvedValue([account("a-me", "Corriente Persona", "checking", "$1", { scope: "personal", ownerMemberId: ME })]);
  api.category.tree.mockResolvedValue([
    { id: "c1", parentId: null, kind: "expense", name: "Supermercado", icon: null, isArchived: false, sortOrder: 0, children: [] },
  ]);
  api.participant.list.mockResolvedValue([{ id: "p-1", name: "Amiga Prueba", inUse: true }]);
  api.split.preview.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.tx.list.mockResolvedValue(
    txPage(
      row("sh1", "Supermercado Prueba", { isShared: true, payerMemberId: PARTNER, accountName: "" }, hiddenAccount),
      row("st1", "Pago Prueba", transfer, { categoryName: null, isSettlement: true, accountId: "a-me", accountName: "Corriente Persona" }, hiddenCounter),
      row("ex1", "Café Prueba", { accountId: "a-me", accountName: "Corriente Persona" }),
    ),
  );
  api.tx.get.mockImplementation((id: string) => Promise.resolve(details[id]));
  api.tx.delete.mockResolvedValue(null);
  api.tx.editDetails.mockResolvedValue(sharedDetail);
});
afterEach(() => {
  vi.resetAllMocks();
});

describe("a hidden account on screen", () => {
  it("the list names whose account it is, on either side, and the filter does not offer it", async () => {
    renderApp("/transactions");
    for (const name of [/Supermercado Prueba/, /Pago Prueba/]) {
      const tr = await rowOf(name);
      expect(tr).toHaveTextContent(LABEL);
      const icon = tr.querySelector("svg.lucide-eye-off");
      expect(icon).toHaveAttribute("aria-hidden", "true");
      expect(icon!.closest(".text-muted-foreground")).toHaveTextContent(LABEL);
    }
    // Contrast: an account this Mac has keeps its name and no icon.
    const own = await rowOf(/Café Prueba/);
    expect(own).toHaveTextContent("Corriente Persona");
    expect(own.querySelector("svg.lucide-eye-off")).toBeNull();
    const filter = screen.getByLabelText("Filtrar por cuenta");
    expect(filter).toHaveTextContent("Todas las cuentas");
    expect(filter).not.toHaveTextContent(LABEL);

    await i18n.changeLanguage("en");
    expect(await rowOf(/Supermercado Prueba/)).toHaveTextContent("Pareja Prueba's account");
  });

  it("the dialog of a shared expense changes its date, description, note and category only", async () => {
    const d = await openEntry("sh1");
    expect(
      await d.findByText(
        "Pareja Prueba pagó con una cuenta que no ves. Aquí puedes cambiar la fecha, la descripción, la nota y la categoría; lo demás se cambia en el Mac de Pareja Prueba.",
      ),
    ).toBeInTheDocument();
    for (const field of ["Fecha", "Descripción", "Nota", "Categoría"]) expect(d.getByLabelText(field)).toBeEnabled();
    for (const field of ["Cuenta", "Monto"]) {
      expect(d.getByText(field)).toBeInTheDocument();
      expect(d.queryByRole("textbox", { name: field })).toBeNull();
      expect(d.queryByRole("combobox", { name: field })).toBeNull();
    }
    expect(d.getByText(LABEL)).toBeInTheDocument();
    expect(d.getByText("$45.990")).toBeInTheDocument();
    expect(d.getAllByText("$22.995")).toHaveLength(2);
    expect(d.queryByRole("radio")).toBeNull();
    expect(d.queryByText("Compartir")).toBeNull();
    expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();

    fireEvent.change(d.getByLabelText("Descripción"), { target: { value: "Feria" } });
    fireEvent.change(d.getByLabelText("Nota"), { target: { value: "con boleta" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const opened = { id: "sh1", date: "2026-12-20", description: "Supermercado Prueba", memo: "", categoryId: "c1" };
    await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledWith({ ...opened, description: "Feria", memo: "con boleta" }, opened));
    expect(api.tx.update).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("an account hidden while its dialog is open says why nothing was saved", async () => {
    details.sh1 = detail("sh1", "Supermercado Prueba", { payerMemberId: ME, split: { mode: "equal", shares } });
    const d = await openEntry("sh1");
    const save = await d.findByRole("button", { name: "Guardar" });
    details.sh1 = sharedDetail;
    api.tx.update.mockRejectedValue(new ApiError("CONFLICT", "x"));
    fireEvent.change(d.getByLabelText("Descripción"), { target: { value: "Feria" } });
    fireEvent.click(save);
    expect(
      await d.findByText("No se guardó: ahora solo Pareja Prueba puede cambiar el monto, la cuenta o el reparto, en su Mac."),
    ).toBeInTheDocument();
  });

  it("the read-only summaries say where it is deleted, and only a payment between members is deleted here", async () => {
    const elsewhere = "Usa una cuenta de Pareja Prueba que no ves. Solo se puede eliminar en el Mac de Pareja Prueba.";
    for (const id of ["cu1", "rb1"]) {
      const { unmount } = renderApp(`/transactions?entryId=${id}`);
      const d = within(await screen.findByRole("dialog"));
      expect(await d.findByText(elsewhere)).toBeInTheDocument();
      expect(d.getAllByText(LABEL).length).toBeGreaterThan(0);
      expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();
      expect(d.queryByRole("textbox")).toBeNull();
      unmount();
    }
    const d = await openEntry("st1");
    expect(
      await d.findByText("Para cambiar este pago, elimínalo y regístralo de nuevo. Eliminarlo cambia también el saldo de Pareja Prueba."),
    ).toBeInTheDocument();
    expect(d.getByText(LABEL)).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await screen.findByText("Transacción eliminada")).toBeInTheDocument();
    expect(api.tx.delete).toHaveBeenCalledWith("st1");
    // It is recorded again, never restored.
    expect(screen.queryByRole("button", { name: "Deshacer" })).toBeNull();
  });

  it("Eliminar on a reimbursement hidden while its dialog is open says where it is deleted", async () => {
    details.rb1 = detail("rb1", "Reembolso Prueba", transfer, { reimbursedParticipantId: "p-1", toAccountId: "a-me" });
    const d = await openEntry("rb1");
    const remove = await d.findByRole("button", { name: "Eliminar" });
    details.rb1 = reimbursementDetail;
    api.tx.delete.mockRejectedValue(new ApiError("CONFLICT", "x"));
    fireEvent.click(remove);
    expect(
      await d.findByText("Usa una cuenta de Pareja Prueba que no ves. Solo se puede eliminar en el Mac de Pareja Prueba."),
    ).toBeInTheDocument();
    expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();
    await waitFor(() => expect(d.getByRole("button", { name: "Cerrar" })).toHaveFocus());
    expect(screen.queryByText("Esto entra en conflicto con datos existentes.")).toBeNull();
  });

  it("Eliminar reads the entry once, so a second read that fails can't blame a share paid back", async () => {
    details.rb1 = detail("rb1", "Reembolso Prueba", transfer, { reimbursedParticipantId: "p-1", toAccountId: "a-me" });
    const d = await openEntry("rb1");
    const remove = await d.findByRole("button", { name: "Eliminar" });
    api.tx.delete.mockRejectedValue(new ApiError("CONFLICT", "x"));
    api.tx.get.mockReset();
    api.tx.get.mockResolvedValueOnce(reimbursementDetail).mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(remove);
    expect(await d.findByText(/^Usa una cuenta de Pareja Prueba que no ves/)).toBeInTheDocument();
    expect(d.queryByText(/ya hay un reembolso/)).toBeNull();
  });

  it("the card page: Eliminar on a purchase whose card was hidden while open says where it is deleted", async () => {
    const card = account("a-card", "Visa Prueba", "credit_card", "$1", { scope: "personal", ownerMemberId: PARTNER });
    api.account.list.mockResolvedValue([card]);
    api.account.get.mockResolvedValue({ ...card, openingBalance: null });
    api.card.summary.mockResolvedValue({
      accountId: "a-card",
      currency: "CLP",
      creditLimit: null,
      statementDay: null,
      dueDay: null,
      used: money("$45.990"),
      available: null,
      closed: null,
      open: null,
      linked: null,
      usedShare: null,
      limitState: null,
      excluded: [],
      converted: [],
      plans: [
        {
          entryId: "cu1",
          accountId: "a-card",
          description: "Refrigerador Prueba",
          purchaseDate: "2026-12-20",
          categoryId: "c1",
          nextNumber: 1,
          nextDueMonth: "2027-01",
          installments: 1,
          installmentAmount: money("$45.990"),
          remaining: money("$45.990"),
        },
      ],
    } as unknown as CardSummaryDto);
    details.cu1 = { ...cuotasDetail, ...visible, accountId: "a-card" };
    renderApp("/cards/a-card");
    fireEvent.click(await screen.findByRole("button", { name: /^Ver compra Refrigerador Prueba/ }));
    const d = within(await screen.findByRole("dialog"));
    details.cu1 = cuotasDetail;
    api.tx.delete.mockRejectedValue(new ApiError("CONFLICT", "x"));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    expect(
      await d.findByText("Usa una cuenta de Pareja Prueba que no ves. Solo se puede eliminar en el Mac de Pareja Prueba."),
    ).toBeInTheDocument();
    expect(d.queryByText(/ya hay un reembolso/)).toBeNull();
    expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();
    await waitFor(() => expect(d.getByRole("button", { name: "Cerrar" })).toHaveFocus());
  });

  it("a payment's toast has no Deshacer once one of its accounts was hidden while its dialog was open", async () => {
    const seen = detail("st1", "Pago Prueba", transfer, { isSettlement: true, toAccountId: "a-me" });
    for (const [now, offered] of [[seen, true], [settlementDetail, false]] as const) {
      details.st1 = seen;
      const { unmount } = renderApp("/transactions?entryId=st1");
      const remove = await within(await screen.findByRole("dialog")).findByRole("button", { name: "Eliminar" });
      details.st1 = now;
      fireEvent.click(remove);
      expect(await screen.findByText("Transacción eliminada")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Deshacer" }) !== null).toBe(offered);
      toast.dismiss();
      await waitFor(() => expect(screen.queryByText("Transacción eliminada")).toBeNull());
      unmount();
    }
  });

  it("a friend's group under the partner cannot be reimbursed here, and says where", async () => {
    const group = (owner: string, name: string, isAccountHidden: boolean) =>
      ({
        ownerMemberId: owner,
        participantId: `p-${owner}`,
        participantName: name,
        currency: "CLP",
        amount: money("$18.000"),
        shares: [{ shareId: `s-${owner}`, entryId: "e-1", date: "2026-12-20", description: "Cena", amount: money("$18.000") }],
        isAccountHidden,
      }) as ReceivableDto;
    const summary: SettleUpDto = {
      balances: [],
      entries: [],
      receivables: [group(PARTNER, "Amiga Prueba", true), group(ME, "Amigo Prueba", false)],
    };
    api.settleUp.summary.mockResolvedValue(summary);
    renderApp("/settle-up");
    const button = await screen.findByRole("button", { name: /Registrar reembolso de Amiga Prueba/ });
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).toHaveAccessibleDescription("Este reembolso se registra en el Mac de Pareja Prueba.");
    fireEvent.click(button);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: /Registrar reembolso de Amigo Prueba/ })).not.toHaveAttribute("aria-disabled");
  });
});
