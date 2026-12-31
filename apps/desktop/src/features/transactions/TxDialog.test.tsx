import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type AccountDto } from "@mr-krabs/api-client";

import { categoryOptions } from "./categoryOptions";
import { TxDialog, type TxDialogProps } from "./TxDialog";

const account: AccountDto = {
  id: "a1",
  name: "Corriente Prueba",
  kind: "checking",
  currency: "CLP",
  scope: "household",
  ownerMemberId: null,
  visibility: "shared_full",
  institution: null,
  numberMask: null,
  isArchived: false,
  sortOrder: 0,
  creditLimit: null,
  statementDay: null,
  dueDay: null,
  linkedAccountId: null,
  systemRole: null,
};

function renderDialog(props: Partial<TxDialogProps> = {}) {
  const onSubmit = props.onSubmit ?? vi.fn().mockResolvedValue(undefined);
  render(
    <TxDialog
      open
      onOpenChange={() => {}}
      mode="create"
      accounts={[account]}
      categories={{ expense: [{ id: "c1", name: "Supermercado" }], income: [{ id: "c2", name: "Sueldo" }] }}
      onSubmit={onSubmit}
      {...props}
    />,
  );
  return { d: within(screen.getByRole("dialog")), onSubmit };
}

describe("TxDialog", () => {
  it("switching expense → income clears a category the income list doesn't have (F15)", async () => {
    const { d, onSubmit } = renderDialog();
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    expect(d.getByLabelText("Categoría")).toHaveValue("");
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("Eliminar runs once while a delete is in flight (F13)", async () => {
    let finish!: () => void;
    const onDelete = vi.fn(() => new Promise<void>((r) => (finish = r)));
    const { d } = renderDialog({ mode: "edit", onDelete });
    const button = d.getByRole("button", { name: "Eliminar" });
    fireEvent.click(button);
    fireEvent.click(button);
    expect(onDelete).toHaveBeenCalledTimes(1);
    // R4: aria-disabled while in flight, so Eliminar keeps focus (M3 U2 F30).
    expect(button).toHaveAttribute("aria-disabled", "true");
    const save = d.getByRole("button", { name: "Guardar" });
    expect(save).toHaveAttribute("aria-disabled", "true");
    expect(save).not.toHaveAttribute("disabled"); // Design/DEC-1005
    finish();
    await waitFor(() => expect(button).not.toHaveAttribute("aria-disabled"));
  });

  it("each type radio carries the MASTER §5 focus ring (F10)", () => {
    const { d } = renderDialog();
    for (const name of ["Gasto", "Ingreso", "Transferencia"]) {
      const label = d.getByRole("radio", { name }).closest("label");
      expect(label?.className).toContain("has-[:focus-visible]:ring-[3px]");
    }
  });

  it("a field error for a control not shown, or an unmapped path, reaches the form-level alert (F16)", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue(new ApiError("VALIDATION", "dev", { categoryId: "errors.field.required" }));
    const { d } = renderDialog({ onSubmit });
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    fireEvent.change(d.getByLabelText("Desde"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Hacia"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("alert")).toHaveTextContent("Revisa los datos ingresados.");
  });

  it("DEC-127: notTemplate on the recurring link (no control) reads as its own copy in the form-level alert", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue(new ApiError("VALIDATION", "dev", { recurringLink: "errors.field.notTemplate" }));
    const { d } = renderDialog({ onSubmit });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("alert")).toHaveTextContent(
      "El movimiento debe usar la cuenta y la categoría de la regla que paga",
    );
  });

  it("a server field value outside errors.field.* shows the generic field text (F17)", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("VALIDATION", "dev", { amount: "tx.title" }));
    const { d } = renderDialog({ onSubmit });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Revisa este campo")).toBeInTheDocument();
    expect(d.queryByText("Transacciones")).not.toBeInTheDocument();
  });

  it("NOT_IMPLEMENTED from a save shows the muted not-yet-available line, not an error (F18)", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "tx_create"));
    const { d } = renderDialog({ onSubmit });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const status = await d.findByRole("status");
    expect(status).toHaveTextContent("Esta función llega en una próxima versión.");
    expect(status.className).not.toContain("text-destructive");
    expect(d.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("a whitespace-only amount is blocked as required (F24)", async () => {
    const { d, onSubmit } = renderDialog();
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "   " } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(d.getByLabelText("Monto")).toHaveAttribute("aria-invalid", "true"));
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("switching to transfer and back keeps the original type's category (F41)", () => {
    const { d } = renderDialog();
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c2" } });
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    expect(d.getByLabelText("Categoría")).toHaveValue("c2");
  });

  it("CURRENCY_MISMATCH whose field key has no copy also shows the code's own copy (X-13)", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue(new ApiError("CURRENCY_MISMATCH", "dev", { "amount.amount": "errors.currencyMismatch" }));
    const { d } = renderDialog({ onSubmit });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("alert")).toHaveTextContent("La moneda no coincide con la de la cuenta.");
    expect(d.getByLabelText("Monto")).toHaveAttribute("aria-invalid", "true");
  });

  it("editing a transaction whose category the picker can't show doesn't re-send it silently (X-13 F1)", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    const { d } = renderDialog({
      mode: "edit",
      onSubmit,
      initial: {
        id: "t1",
        kind: "expense",
        date: "2026-11-20",
        description: "Feria",
        memo: "",
        accountId: "a1",
        categoryId: "cx-archived",
        toAccountId: null,
        amount: { minor: "1", currency: "CLP", display: "$1" },
        status: "pending",
        deleted: false,
        recurringRuleId: null,
        installment: null,
        toAmount: null,
        payerMemberId: null,
        attributedMemberId: null,
        split: null,
        isSettlement: false,
      },
    });
    expect(d.getByLabelText("Categoría")).toHaveValue("");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("CURRENCY_MISMATCH with its own errors.field copy shows it once, under the field (X-13 F4)", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue(new ApiError("CURRENCY_MISMATCH", "dev", { "amount.amount": "errors.field.currencyMismatch" }));
    const { d } = renderDialog({ onSubmit });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("No coincide con la moneda de la cuenta")).toBeInTheDocument();
    expect(d.queryByRole("alert")).not.toBeInTheDocument();
  });

  const editExpense = (categoryId: string) => ({
    id: "t1",
    kind: "expense" as const,
    date: "2026-11-20",
    description: "Feria",
    memo: "",
    accountId: "a1",
    categoryId,
    toAccountId: null,
    amount: { minor: "1", currency: "CLP", display: "$1" },
    status: "pending" as const,
    deleted: false,
    recurringRuleId: null,
    installment: null,
    toAmount: null,
    payerMemberId: null,
    attributedMemberId: null,
    split: null,
    isSettlement: false,
  });

  it("with the expense tree unavailable, an edit keeps its category as the current one and saves (X-13 F10)", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    const { d } = renderDialog({
      mode: "edit",
      onSubmit,
      categories: { expense: undefined, income: [{ id: "c2", name: "Sueldo" }] },
      initial: editExpense("c1"),
    });
    expect(d.getByLabelText("Categoría")).toHaveValue("c1");
    expect(d.getByRole("option", { name: "Categoría actual" })).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ categoryId: "c1" }), expect.objectContaining({ categoryId: "c1" })));
  });

  it("an edit whose category is no longer offered says so when the dialog opens (X-13 F11)", () => {
    const { d } = renderDialog({ mode: "edit", initial: editExpense("cx-archived") });
    expect(d.getByText("Está archivada; elige otra opción")).toBeInTheDocument();
    expect(d.getByLabelText("Categoría")).toHaveAttribute("aria-invalid", "true");
  });
});

describe("TxDialog preset (calendar quick-add, calendar.md)", () => {
  it("opens in create mode with the preset date, kind and category", () => {
    const { d } = renderDialog({ preset: { date: "2026-11-12", kind: "income", categoryId: "c2" } });
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-11-12");
    expect(d.getByRole("radio", { name: "Ingreso" })).toBeChecked();
    expect(d.getByLabelText("Categoría")).toHaveValue("c2");
  });

  it("drops a preset category the kind's list doesn't offer (an archived row passes none)", () => {
    const { d } = renderDialog({ preset: { date: "2026-11-03", kind: "expense", categoryId: "gone" } });
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-11-03");
    expect(d.getByRole("radio", { name: "Gasto" })).toBeChecked();
    expect(d.getByLabelText("Categoría")).toHaveValue("");
  });

  it("a date-only preset keeps the expense default", () => {
    const { d } = renderDialog({ preset: { date: "2026-11-01" } });
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-11-01");
    expect(d.getByRole("radio", { name: "Gasto" })).toBeChecked();
  });
});

describe("M1 follow-ups in the dialog (X-14)", () => {
  const detailOf = (categoryId: string | null) => ({
    id: "t1",
    kind: "expense" as const,
    date: "2026-11-20",
    description: "",
    memo: "",
    accountId: "a1",
    toAccountId: null,
    categoryId,
    amount: { minor: "100000", currency: "CLP", display: "1.000" },
    status: "pending" as const,
  });

  it("#33 F18: picking a valid category clears the dropped-category message", () => {
    const { d } = renderDialog({ mode: "edit", initial: detailOf("archived-one") as never });
    const select = d.getByLabelText("Categoría");
    expect(select).toHaveAttribute("aria-invalid", "true");
    expect(d.getByText("Está archivada; elige otra opción")).toBeInTheDocument();
    fireEvent.change(select, { target: { value: "c1" } });
    expect(d.queryByText("Está archivada; elige otra opción")).toBeNull();
    expect(select).not.toHaveAttribute("aria-invalid", "true");
  });

  it("#33 F18: switching type clears the dropped-category message too", () => {
    const { d } = renderDialog({ mode: "edit", initial: detailOf("archived-one") as never });
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    expect(d.queryByText("Está archivada; elige otra opción")).toBeNull();
  });

  it("#33 F19: when the tree recovers mid-dialog the select shows the stored category it will send", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    const props = {
      open: true,
      onOpenChange: () => {},
      mode: "edit" as const,
      initial: detailOf("c1") as never,
      accounts: [account],
      onSubmit,
    };
    const { rerender } = render(<TxDialog {...props} categories={{ expense: undefined, income: undefined }} />);
    const d = within(screen.getByRole("dialog"));
    expect(d.getByLabelText("Categoría")).toHaveValue("c1"); // "Categoría actual"
    rerender(<TxDialog {...props} categories={{ expense: [{ id: "c1", name: "Supermercado" }], income: [] }} />);
    expect(d.getByLabelText("Categoría")).toHaveValue("c1");
    expect(d.getByRole("option", { name: "Supermercado" })).toHaveProperty("selected", true);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledWith(expect.objectContaining({ categoryId: "c1" }), expect.objectContaining({ categoryId: "c1" })));
  });

  it("#31 F22: a save whose account isn't listed is stopped at the account field, never sent with currency \"\"", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    const { d } = renderDialog({ mode: "edit", initial: { ...detailOf("c1"), accountId: "gone" } as never, accounts: [account], onSubmit });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    // The select can't show an account the list doesn't have: the user is asked to pick one.
    expect(await d.findByText("Este campo es obligatorio")).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("#31 F42: Cancel and Escape do nothing while a save is in flight", async () => {
    let finish!: () => void;
    const onSubmit = vi.fn(() => new Promise<void>((r) => (finish = r)));
    const onOpenChange = vi.fn();
    const { d } = renderDialog({ onSubmit, onOpenChange });
    fireEvent.change(d.getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(d.getByLabelText("Categoría"), { target: { value: "c1" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const cancel = d.getByRole("button", { name: "Cancelar" });
    expect(cancel).toHaveAttribute("aria-disabled", "true");
    expect(cancel).not.toHaveAttribute("disabled"); // Design/DEC-1005
    fireEvent.click(cancel);
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onOpenChange).not.toHaveBeenCalledWith(false);
    finish();
    await waitFor(() => expect(cancel).not.toHaveAttribute("aria-disabled"));
    fireEvent.click(cancel);
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});

describe("root groups are pickable (DEC-55)", () => {
  const tree = [
    {
      id: "g1", parentId: null, kind: "expense", name: "Comida", icon: null, isArchived: false, sortOrder: 0,
      children: [{ id: "c1", parentId: "g1", kind: "expense", name: "Supermercado", icon: null, isArchived: false, sortOrder: 0, children: [] }],
    },
  ] as never;

  it("F67: a transaction stored on a live root group opens in edit with that group selected", () => {
    const { d } = renderDialog({
      mode: "edit",
      categories: { expense: categoryOptions(tree), income: [] },
      initial: {
        id: "t1", kind: "expense", date: "2026-11-20", description: "", memo: "", accountId: "a1", toAccountId: null,
        categoryId: "g1", amount: { minor: "100000", currency: "CLP", display: "1.000" }, status: "pending",
      } as never,
    });
    expect(d.queryByText("Está archivada; elige otra opción")).toBeNull();
    expect(d.getByLabelText("Categoría")).toHaveValue("g1");
    // The group is the first option inside its own optgroup.
    const group = d.getByRole("group", { name: "Comida" });
    expect(within(group).getAllByRole("option").map((o) => o.textContent)).toEqual(["Comida", "Supermercado"]);
  });
});
