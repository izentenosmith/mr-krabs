// Design alignment, the final check's fixes in the forms (Design/DEC-1064: FC-2, FB-3, FC-5, FB-4).
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type ReceivableDto } from "@mr-krabs/api-client";

import { ConditionRow, type ConditionPart } from "@/features/rules/ConditionRow";
import { RuleDialog } from "@/features/rules/RuleDialog";
import { BLANK_START, newCondition } from "@/features/rules/ruleForm";
import { MemberDialog } from "@/features/settings/MemberDialog";
import { ReimbursementDialog } from "@/features/settle-up/ReimbursementDialog";
import { TxDialog } from "@/features/transactions/TxDialog";
import { setField } from "@/test/setField";

import { account } from "./harness";
import { deferred, me, partner } from "./m3-fixtures";

const noop = () => {};
const REQUIRED = "Este campo es obligatorio";
/** Rust's refusal; as over IPC, it never arrives in the same task as the request. */
const refuse = (fields: Record<string, string>) =>
  vi.fn(() => new Promise<never>((_, reject) => setTimeout(() => reject(new ApiError("VALIDATION", "x", fields)))));
const personal = account("p1", "Personal Prueba", "checking", "$0", { scope: "personal", ownerMemberId: me.id }).account;
const shared = account("h1", "Hogar Prueba", "checking", "$0").account;
const enterIn = (el: HTMLElement) => {
  act(() => el.focus());
  fireEvent.submit(el.closest("form")!);
};
const guardar = () => {
  const save = screen.getByRole("button", { name: "Guardar" });
  act(() => save.focus());
  fireEvent.click(save);
};
const alerts = () => screen.queryAllByRole("alert").map((a) => a.textContent);

describe("FC-2 · a refusal by Enter in the refused field or group is announced, once; from elsewhere focus reads it", () => {
  const names = { category: () => undefined, account: () => undefined } as never;

  describe("Reglas", () => {
    const open = (fields: Record<string, string>) =>
      render(<RuleDialog start={BLANK_START} accounts={[personal]} categories={[]} names={names} baseCurrency="CLP" onSubmit={refuse(fields)} onClose={noop} />);

    it("Enter in the text, each time", async () => {
      open({ "conditions.0.text": "errors.field.required" });
      const text = screen.getByLabelText("Descripción");
      for (let times = 0; times < 2; times++) {
        enterIn(text);
        await waitFor(() => expect(alerts()).toEqual(["Escribe un texto."]));
        expect(text).toHaveFocus();
      }
    });

    it("Guardar: focus goes to the text, which reads it", async () => {
      open({ "conditions.0.text": "errors.field.required" });
      guardar();
      const text = screen.getByLabelText("Descripción");
      await waitFor(() => expect(text).toHaveFocus());
      expect(text).toHaveAccessibleDescription("Escribe un texto.");
      expect(alerts()).toEqual([]);
    });
  });

  const row = (condition: object, error?: Partial<Record<ConditionPart, string>>) => (
    <ConditionRow condition={{ ...newCondition(), ...condition } as never} n={1} accounts={[personal]} names={names} currency="CLP" locked={false} errorOf={(p) => error?.[p]} onChange={noop} onRemove={noop} />
  );
  it.each([
    ["the operator", { field: "description" }, "op", "Operador"],
    ["the amount", { field: "amount", op: "is" }, "from", "Monto"],
    ["the amount, its other end", { field: "amount", op: "is" }, "to", "Monto"],
    ["a range's start", { field: "amount", op: "between" }, "from", "Desde"],
    ["a range's end", { field: "amount", op: "between" }, "to", "Hasta"],
    ["the account", { field: "account", op: "is" }, "accountId", "Cuenta"],
  ] as const)("a condition: %s", (_, condition, part, label) => {
    const { rerender, unmount } = render(row(condition));
    act(() => screen.getByLabelText(label).focus());
    rerender(row(condition, { [part]: "Un error" }));
    expect(alerts()).toEqual(["Un error"]);
    unmount();
    // Focus elsewhere in the same condition: it will come and read the message.
    const other = render(row(condition));
    act(() => screen.getByLabelText("Campo").focus());
    other.rerender(row(condition, { [part]: "Un error" }));
    expect(alerts()).toEqual([]);
  });

  describe("the member's colour", () => {
    const open = () =>
      render(<MemberDialog member={me} other={partner} onOpenChange={noop} onSubmit={refuse({ color: "errors.field.inUse" })} onHouseholdFull={noop} onCloseAutoFocus={noop} />);
    const chosen = () => screen.getAllByRole("radio").find((r) => (r as HTMLInputElement).checked)!;

    it("Enter in the group", async () => {
      open();
      enterIn(chosen());
      await waitFor(() => expect(alerts()).toEqual(["Revisa este campo"]));
      expect(chosen()).toHaveFocus();
    });

    it("Guardar, or Enter in Nombre: focus goes to the group, which reads it", async () => {
      open();
      guardar();
      await waitFor(() => expect(chosen()).toHaveFocus());
      expect(screen.getByRole("radiogroup")).toHaveAccessibleDescription("Revisa este campo");
      expect(alerts()).toEqual([]);
      enterIn(screen.getByLabelText("Nombre"));
      await waitFor(() => expect(chosen()).toHaveFocus());
      expect(alerts()).toEqual([]);
    });
  });

  describe("Reembolso's Partes", () => {
    it("Enter in any of its boxes; Guardar goes to the first", async () => {
      reimbursement(refuse({ shareIds: "errors.field.required" }));
      const boxes = screen.getAllByRole("checkbox");
      enterIn(boxes[1]!);
      await waitFor(() => expect(alerts()).toEqual([REQUIRED]));
      expect(boxes[0]).toHaveFocus();
      guardar();
      await waitFor(() => expect(boxes[0]).toHaveFocus());
      expect(alerts()).toEqual([]);
    });
  });
});

function reimbursement(onSubmit = vi.fn(() => Promise.resolve())) {
  const money = { minor: "7", currency: "CLP", display: "$10.000" };
  const group = {
    ownerMemberId: me.id,
    participantId: "f1",
    participantName: "Amiga Prueba",
    currency: "CLP",
    amount: money,
    shares: ["s1", "s2"].map((shareId) => ({ shareId, transactionId: shareId, date: "2026-12-01", description: `Cena ${shareId}`, amount: money })),
  } as unknown as ReceivableDto;
  render(<ReimbursementDialog group={group} people={{ members: [me], meId: me.id }} accounts={[personal]} today="2026-12-30" onOpenChange={noop} onSubmit={onSubmit} onCloseAutoFocus={noop} />);
}

const openTx = (onSubmit = vi.fn(() => Promise.resolve()), ...cards: (typeof shared)[]) => {
  render(<TxDialog open onOpenChange={noop} mode="create" accounts={[personal, shared, ...cards]} categories={{ expense: [{ id: "c1", name: "Supermercado" }], income: [] }} household={{ status: "ready", members: [me, partner], participants: [] }} onSubmit={onSubmit} />);
  fireEvent.change(screen.getByLabelText("Cuenta"), { target: { value: "p1" } });
  fireEvent.click(screen.getByRole("switch", { name: "Compartir" }));
};

describe("FB-3 · the household message shows once under Cuenta and is read once", () => {
  const MESSAGE = "Los gastos de una cuenta del hogar ya son del hogar; no se comparten.";

  it("as a note, then as the refusal in its place, then as a note again", async () => {
    // Answered inside act with time to spare, so the page renders last, as it can in the app: a focus
    // moved before the message shows would have it read and announced.
    let answer = deferred<never>();
    openTx(vi.fn(() => (answer = deferred<never>()).promise) as never);
    const refuseIt = () => act(async () => {
        answer.reject(new ApiError("VALIDATION", "x", { split: "errors.field.householdAccount" }));
        await new Promise((r) => setTimeout(r, 10));
      });
    const cuenta = screen.getByLabelText("Cuenta");
    fireEvent.change(cuenta, { target: { value: "h1" } });
    expect(screen.getByText(MESSAGE)).toHaveClass("text-muted-foreground");
    setField(screen.getByLabelText("Categoría"), "c1");
    // Picking returns focus to the field a moment later.
    await waitFor(() => expect(screen.getByLabelText("Categoría")).toHaveFocus());
    fireEvent.change(screen.getByLabelText("Monto"), { target: { value: "1000" } });
    fireEvent.change(screen.getByLabelText("Descripción"), { target: { value: "Pan" } });
    guardar();
    await act(async () => {});
    await refuseIt();
    expect(cuenta).toHaveAttribute("aria-invalid", "true");
    expect(screen.getAllByText(MESSAGE)).toHaveLength(1);
    expect(screen.getByText(MESSAGE)).toHaveClass("text-destructive");
    expect(cuenta).toHaveAccessibleDescription(MESSAGE);
    // Focus came from Guardar and read it: it isn't announced as well.
    expect(cuenta).toHaveFocus();
    expect(alerts()).toEqual([]);
    enterIn(cuenta);
    await act(async () => {});
    await refuseIt();
    expect(alerts()).toEqual([MESSAGE]);
    fireEvent.change(cuenta, { target: { value: "p1" } });
    await waitFor(() => expect(screen.queryByText(MESSAGE)).not.toBeInTheDocument());
    fireEvent.change(cuenta, { target: { value: "h1" } });
    expect(screen.getByText(MESSAGE)).toHaveClass("text-muted-foreground");
  });

  it("under Tarjeta too, for a purchase in cuotas", async () => {
    const card = account("k1", "Tarjeta Hogar", "credit_card", "$0").account;
    openTx(refuse({ split: "errors.field.householdAccount" }) as never, card);
    fireEvent.click(screen.getByRole("radio", { name: "En cuotas" }));
    const tarjeta = screen.getByLabelText("Tarjeta");
    fireEvent.change(tarjeta, { target: { value: "k1" } });
    expect(screen.getByText(MESSAGE)).toHaveClass("text-muted-foreground");
    setField(screen.getByLabelText("Categoría"), "c1");
    fireEvent.change(screen.getByLabelText("Precio"), { target: { value: "1000" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Cuotas" }), { target: { value: "3" } });
    fireEvent.change(screen.getByLabelText("Valor cuota"), { target: { value: "400" } });
    fireEvent.change(screen.getByLabelText("Descripción"), { target: { value: "Pan" } });
    guardar();
    await waitFor(() => expect(tarjeta).toHaveAttribute("aria-invalid", "true"));
    expect(screen.getAllByText(MESSAGE)).toHaveLength(1);
    expect(tarjeta).toHaveAccessibleDescription(MESSAGE);
  });

  it("another problem in Cuenta shows beside the note, and both are read", async () => {
    openTx(refuse({ accountId: "errors.field.archived" }) as never);
    const cuenta = screen.getByLabelText("Cuenta");
    fireEvent.change(cuenta, { target: { value: "h1" } });
    setField(screen.getByLabelText("Categoría"), "c1");
    fireEvent.change(screen.getByLabelText("Monto"), { target: { value: "1000" } });
    fireEvent.change(screen.getByLabelText("Descripción"), { target: { value: "Pan" } });
    guardar();
    await waitFor(() => expect(cuenta).toHaveAttribute("aria-invalid", "true"));
    expect(screen.getByText(MESSAGE)).toHaveClass("text-muted-foreground");
    expect(cuenta).toHaveAccessibleDescription(new RegExp(`^${MESSAGE} .+`));
  });
});

describe("FC-5, FB-4 · what stands by a control is in its description", () => {
  it("Reembolso's line under Partes, before its error", async () => {
    reimbursement(refuse({ shareIds: "errors.field.required" }));
    const partes = screen.getByRole("group", { name: "Partes" });
    const hint = screen.getByText(/^Solo partes completas/).textContent!;
    expect(partes).toHaveAccessibleDescription(hint);
    guardar();
    await waitFor(() => expect(partes).toHaveAccessibleDescription(`${hint} ${REQUIRED}`));
  });

  it("the colour's swap note, before its error, only while there is a swap", async () => {
    render(<MemberDialog member={me} other={partner} onOpenChange={noop} onSubmit={refuse({ color: "errors.field.inUse" })} onHouseholdFull={noop} onCloseAutoFocus={noop} />);
    const group = screen.getByRole("radiogroup", { name: "Color" });
    expect(group).not.toHaveAccessibleDescription();
    fireEvent.click(within(group).getAllByRole("radio").find((r) => !(r as HTMLInputElement).checked)!);
    const note = screen.getByText(/^Pareja Prueba pasará a usar/).textContent!;
    expect(group).toHaveAccessibleDescription(note);
    guardar();
    await waitFor(() => expect(group).toHaveAccessibleDescription(`${note} Revisa este campo`));
  });

  it("the split's %", () => {
    openTx();
    fireEvent.click(screen.getByRole("radio", { name: "Porcentaje" }));
    for (const { displayName } of [me, partner]) expect(screen.getByLabelText(`Porcentaje de ${displayName}`)).toHaveAccessibleDescription("%");
  });
});
