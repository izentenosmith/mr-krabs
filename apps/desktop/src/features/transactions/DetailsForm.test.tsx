// M7 REQ-705 (MASTER §5.5): what the acceptance tests leave out of the dialog of an entry whose
// account is hidden. Synthetic data.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type MemberDto, type TxDetailDto } from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";

import { TxDialog, type TxDialogProps } from "./TxDialog";

const members: MemberDto[] = [
  { id: "m-1", displayName: "Persona Prueba", color: "member_a" },
  { id: "m-2", displayName: "Pareja Prueba", color: "member_b" },
];
const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const hidden = {
  id: "sh1",
  kind: "expense",
  date: "2026-12-20",
  description: "Supermercado Prueba",
  memo: "",
  accountId: "",
  categoryId: "c1",
  toAccountId: null,
  amount: money("$45.990"),
  status: "cleared",
  deleted: false,
  recurringRuleId: null,
  installment: null,
  toAmount: null,
  payerMemberId: "m-2",
  attributedMemberId: null,
  split: null,
  isSettlement: false,
  reimbursedParticipantId: null,
  refundReopensDate: false,
  isAccountHidden: true,
  hiddenAccountMemberId: "m-2",
  isCounterAccountHidden: false,
  hiddenCounterAccountMemberId: null,
} as TxDetailDto;
const open: TxDetailDto = { ...hidden, accountId: "a1", isAccountHidden: false, hiddenAccountMemberId: null };
const account = { id: "a1", name: "Corriente Prueba", kind: "checking", currency: "CLP", scope: "household", ownerMemberId: null };

function renderDialog(props: Partial<TxDialogProps>) {
  const onEditDetails = vi.fn().mockResolvedValue(undefined);
  render(
    <TxDialog
      open
      onOpenChange={() => {}}
      mode="edit"
      accounts={[account as TxDialogProps["accounts"][number]]}
      categories={{ expense: [{ id: "c1", name: "Supermercado" }, { id: "c2", name: "Farmacia" }], income: [] }}
      household={{ status: "ready", members, participants: [] }}
      onSubmit={vi.fn()}
      onEditDetails={onEditDetails}
      {...props}
    />,
  );
  return { d: within(screen.getByRole("dialog")), onEditDetails };
}
const notSaved = /^No se guardó: ahora solo Pareja Prueba/;
const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } });

describe("an entry whose account is hidden", () => {
  it("keeps what was typed when the account was hidden meanwhile, and saves it as details", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const { d, onEditDetails } = renderDialog({ initial: open, onSubmit, reread: () => Promise.resolve(hidden) });
    type(d.getByLabelText("Descripción"), "Feria");
    type(d.getByLabelText("Categoría"), "c2");
    type(d.getByLabelText("Monto"), "1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText(notSaved)).toBeInTheDocument();
    expect(d.getByLabelText("Fecha")).toHaveFocus();
    expect(d.queryByRole("textbox", { name: "Monto" })).toBeNull();
    expect(d.getByRole("button", { name: "Cancelar" })).toBeEnabled();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(onEditDetails).toHaveBeenCalledWith(
        { id: "sh1", date: "2026-12-20", description: "Feria", memo: "", categoryId: "c2" },
        { id: "sh1", date: "2026-12-20", description: "Supermercado Prueba", memo: "", categoryId: "c1" },
      ),
    );
  });

  it("Guardar says it too when the account has already left the list", async () => {
    const onSubmit = vi.fn();
    const { d } = renderDialog({ initial: open, accounts: [], onSubmit, reread: () => Promise.resolve(hidden) });
    type(d.getByLabelText("Descripción"), "Feria");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText(notSaved)).toBeInTheDocument();
    expect(d.getByLabelText("Descripción")).toHaveValue("Feria");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("Eliminar on an account hidden meanwhile says where it is deleted, never that a share was paid back", async () => {
    const onDelete = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const { d } = renderDialog({ initial: open, onDelete, reread: () => Promise.resolve(hidden) });
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByText(/^Usa una cuenta de Pareja Prueba que no ves/)).toBeInTheDocument();
    expect(d.queryByText(/ya hay un reembolso/)).toBeNull();
    expect(d.queryByText(notSaved)).toBeNull();
    expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();
    expect(d.getByLabelText("Fecha")).toHaveFocus();
  });

  it("Eliminar refused for a share paid back keeps its own message", async () => {
    const onDelete = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const shared: TxDetailDto = { ...open, split: { mode: "equal", shares: [] } };
    const { d } = renderDialog({ initial: shared, onDelete, reread: () => Promise.resolve(shared) });
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByText(/ya hay un reembolso/)).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Eliminar" })).toHaveFocus();
  });

  it("Eliminar refused on an entry with no shares never says that one was paid back, also when it can't be read again", async () => {
    render(<Toaster />);
    const onDelete = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const { d } = renderDialog({ initial: open, onDelete, reread: () => Promise.reject(new ApiError("INTERNAL", "x")) });
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await screen.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(d.queryByText(/ya hay un reembolso/)).toBeNull();
    expect(d.getByRole("button", { name: "Eliminar" })).toBeEnabled();
  });

  it("with only the friends' part hidden, the four fields open beside the account's name", async () => {
    const receivable = { ...open, isReceivableHidden: true };
    const { d, onEditDetails } = renderDialog({ initial: receivable, onDelete: vi.fn() });
    expect(d.getByText("Corriente Prueba")).toBeInTheDocument();
    expect(
      d.getByText(
        "Lo que deben los amigos de este gasto se lleva en el Mac de Pareja Prueba. Aquí puedes cambiar la fecha, la descripción, la nota y la categoría; lo demás se cambia en el Mac de Pareja Prueba.",
      ),
    ).toBeInTheDocument();
    expect(d.queryByText(/pagó con una cuenta/)).toBeNull();
    expect(d.queryByRole("textbox", { name: "Monto" })).toBeNull();
    expect(d.queryByRole("button", { name: "Eliminar" })).toBeNull();
    type(d.getByLabelText("Fecha"), "2026-12-21");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(onEditDetails).toHaveBeenCalledWith(
        { id: "sh1", date: "2026-12-21", description: "Supermercado Prueba", memo: "", categoryId: "c1" },
        { id: "sh1", date: "2026-12-20", description: "Supermercado Prueba", memo: "", categoryId: "c1" },
      ),
    );
  });

  it("opens on its first field, and the account's label carries its hint", () => {
    const { d } = renderDialog({ initial: hidden });
    expect(d.getByLabelText("Categoría")).toHaveFocus();
    expect(d.getByText("Cuenta de Pareja Prueba").closest("[tabindex]")).toHaveAccessibleDescription("Solo Pareja Prueba ve cuál es.");
  });

  it("a conflict of another cause keeps the full form and its own copy", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("CONFLICT", "x"));
    const { d } = renderDialog({ initial: open, onSubmit, reread: () => Promise.resolve(open) });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("alert")).toBeInTheDocument();
    expect(d.queryByText(notSaved)).toBeNull();
    expect(d.getByRole("textbox", { name: "Monto" })).toBeInTheDocument();
  });

  it("a refused save shows its field's error and stays open; without a date nothing is sent", async () => {
    const onEditDetails = vi.fn().mockRejectedValue(new ApiError("VALIDATION", "x", { categoryId: "errors.field.archived" }));
    const { d } = renderDialog({ initial: hidden, onEditDetails });
    type(d.getByLabelText("Fecha"), "");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(onEditDetails).not.toHaveBeenCalled();
    type(d.getByLabelText("Fecha"), "2026-12-21");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(d.getByLabelText("Categoría")).toHaveAttribute("aria-invalid", "true"));
  });

  it("before the members load, the account reads as the partner's and no sentence lacks its name", () => {
    const { d } = renderDialog({ initial: hidden, household: { status: "pending" } });
    expect(d.getByText("Cuenta de tu pareja")).toBeInTheDocument();
    expect(d.queryByText(/pagó con una cuenta/)).toBeNull();
  });
});
