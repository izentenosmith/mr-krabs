// REQ-1010 criterion 1 (audit F1, M9/DEC-967): when Rust refuses a save, focus goes to the first field
// with a problem, whose message is its description; with no field it is announced and focus stays.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type OccurrenceDto, type RecurringRuleDto, type TxDetailDto } from "@mr-krabs/api-client";

import { AccountDialog } from "@/features/accounts/AccountDialog";
import { CreateCategoryDialog } from "@/features/categories/CreateCategoryDialog";
import { DeleteCategoryDialog } from "@/features/categories/DeleteCategoryDialog";
import { OnboardingForm } from "@/features/onboarding/OnboardingForm";
import { RateDialog } from "@/features/rates/RateDialog";
import { PostDialog } from "@/features/recurring/PostDialog";
import { RuleEditor } from "@/features/recurring/RuleEditor";
import { TxDialog } from "@/features/transactions/TxDialog";

import { account, detail } from "./harness";
import { me } from "./m3-fixtures";

const noop = () => {};
const summary = account("a1", "Cuenta Prueba", "checking", "$0");
const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const categories = { expense: [{ id: "c1", name: "Supermercado" }], income: [] };
const invalid = "errors.field.unknown";
const MESSAGE: Record<string, string> = { [invalid]: "Revisa este campo", "errors.field.mergeRequired": "Esta categoría está en uso" };

type Refuse = (input?: unknown) => Promise<never>;
interface Case {
  name: string;
  show: (refuse: Refuse) => void;
  submit: string;
  /** Wire fields, not in the form's order when there are two. */
  fields: Record<string, string>;
  first: string;
}

const occurrence: OccurrenceDto = {
  ruleId: "r1",
  ruleName: "Arriendo",
  kind: "bill",
  date: "2026-11-05",
  windowEnd: "2026-11-05",
  currency: "CLP",
  expected: { mode: "exact", amount: money("$650.000") },
  overdue: false,
  actionable: true,
  ruleNextDate: "2026-11-05",
};
const rule: RecurringRuleDto = {
  id: "r1",
  name: "Arriendo",
  kind: "bill",
  template: { type: "expense", accountId: "a1", accountName: "Cuenta Prueba", categoryId: "c1", categoryName: "Supermercado" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
  nextDate: "2026-11-05",
  windowDays: 0,
  amount: { mode: "exact", amount: money("$650.000") },
  currency: "CLP",
  description: "Arriendo",
  lastPaid: null,
  split: null,
};
const entry = {
  id: "t1",
  kind: "expense",
  date: "2026-12-20",
  description: "Compra Prueba",
  memo: "",
  accountId: "a1",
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
  isAccountHidden: false,
  hiddenAccountMemberId: null,
  isCounterAccountHidden: false,
  hiddenCounterAccountMemberId: null,
} as TxDetailDto;
const household = { status: "ready" as const, members: [me], participants: [] };

const CASES: Case[] = [
  {
    name: "transaction",
    show: (refuse) =>
      render(<TxDialog open onOpenChange={noop} mode="edit" initial={entry as never} accounts={[summary.account]} categories={categories} onSubmit={refuse} />),
    submit: "Guardar",
    fields: { date: invalid, amount: invalid },
    first: "Monto",
  },
  {
    name: "transaction of a hidden account (DetailsForm)",
    show: (refuse) =>
      render(
        <TxDialog
          open
          onOpenChange={noop}
          mode="edit"
          initial={{ ...entry, accountId: "", isAccountHidden: true, hiddenAccountMemberId: me.id } as never}
          accounts={[summary.account]}
          categories={categories}
          household={household}
          onSubmit={vi.fn()}
          onEditDetails={refuse}
        />,
      ),
    submit: "Guardar",
    fields: { memo: invalid, date: invalid },
    first: "Fecha",
  },
  {
    name: "account",
    show: (refuse) =>
      render(
        <AccountDialog
          state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
          onOpenChange={noop}
          onSubmit={refuse}
          onArchive={vi.fn()}
          onUnarchive={vi.fn()}
          people={{ meId: me.id, members: [me] }}
        />,
      ),
    submit: "Guardar",
    fields: { institution: invalid, name: invalid },
    first: "Nombre",
  },
  {
    name: "rate",
    show: (refuse) => {
      render(
        <RateDialog currency="USD" currencyLabel="USD" base="CLP" baseLabel="CLP" edit={{ date: "2026-12-01", rate: "900" }} defaultDate="2026-12-01" onOpenChange={noop} onSubmit={refuse} onCloseAutoFocus={noop} />,
      );
      // Left as it was, it isn't sent (REQ-720).
      fireEvent.change(screen.getByLabelText("Valor"), { target: { value: "901" } });
    },
    submit: "Guardar",
    fields: { rate: invalid },
    first: "Valor",
  },
  {
    name: "new category",
    show: (refuse) => render(<CreateCategoryDialog kind="expense" parents={[]} parentId={null} name="Luz" onOpenChange={noop} onSubmit={refuse} />),
    submit: "Crear",
    fields: { parentId: invalid, name: invalid },
    first: "Nombre",
  },
  {
    name: "delete category (a search select)",
    show: (refuse) =>
      render(<DeleteCategoryDialog node={{ id: "c1", parentId: null, kind: "expense", name: "Luz", icon: null, isArchived: false, sortOrder: 0, children: [] }} targets={[]} onOpenChange={noop} onSubmit={refuse} />),
    submit: "Eliminar",
    fields: { mergeIntoId: "errors.field.mergeRequired" },
    first: "Mover a",
  },
  {
    name: "recurring rule",
    show: (refuse) => render(<RuleEditor source={{ type: "rule", rule }} accounts={[summary.account]} categories={categories} household={household} onCancel={noop} onSubmit={refuse} />),
    submit: "Guardar",
    fields: { nextDate: invalid, name: invalid },
    first: "Nombre",
  },
  {
    name: "Registrar",
    show: (refuse) => render(<PostDialog occurrence={occurrence} candidates={{ status: "ok", items: [] }} onCancel={noop} onPost={refuse} onLink={vi.fn()} />),
    submit: "Registrar",
    fields: { date: invalid, amount: invalid },
    first: "Monto",
  },
  {
    name: "first screen",
    show: (refuse) => {
      render(<OnboardingForm onSubmit={refuse} />);
      fireEvent.change(screen.getByLabelText("Nombre del hogar"), { target: { value: "Casa" } });
      fireEvent.change(screen.getByLabelText("Tu nombre"), { target: { value: "Ana" } });
    },
    submit: "Comenzar",
    fields: { myName: invalid, name: invalid },
    first: "Nombre del hogar",
  },
];

const press = (name: string) => {
  const save = screen.getByRole("button", { name });
  act(() => save.focus());
  fireEvent.click(save);
  return save;
};

describe.each(CASES)("F1 · a refused save: $name", ({ show, submit, fields, first }) => {
  it("moves focus to the first field with a problem, read with its message, each time it is refused", async () => {
    show(() => Promise.reject(new ApiError("VALIDATION", "refused", fields)));
    for (let times = 0; times < 2; times++) {
      press(submit);
      await waitFor(() => expect(screen.getByLabelText(first)).toHaveFocus());
      const field = screen.getByLabelText(first);
      expect(field).toHaveAttribute("aria-invalid", "true");
      expect(field).toHaveAccessibleDescription(expect.stringContaining(MESSAGE[Object.values(fields)[0]!]!) as unknown as string);
    }
  });

  it("with no field to point at, it is announced and focus stays", async () => {
    show(() => Promise.reject(new ApiError("INTERNAL", "refused")));
    const save = press(submit);
    expect(within(await screen.findByRole("alert")).getByText(/\S/)).toBeInTheDocument();
    expect(save).toHaveFocus();
  });
});

// The form's own check refuses before anything is sent: the same rule, in the order fields are shown and
// not the one they were registered in.
describe("F1 · a save the form itself refuses", () => {
  const empty = "Este campo es obligatorio";
  const pressAndRead = async (first: string) => {
    press("Guardar");
    await waitFor(() => expect(screen.getByLabelText(first)).toHaveFocus());
    // The library's own focus comes later, in a timer.
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.getByLabelText(first)).toHaveFocus();
    expect(screen.getByLabelText(first)).toHaveAccessibleDescription(expect.stringContaining(empty) as unknown as string);
  };

  it("purchase in cuotas: Tarjeta, not Categoría", async () => {
    render(<TxDialog open onOpenChange={noop} mode="create" accounts={[]} categories={categories} onSubmit={vi.fn()} />);
    fireEvent.click(screen.getByRole("radio", { name: "En cuotas" }));
    await pressAndRead("Tarjeta");
  });

  it("a rule turned into a transfer: Desde, not Cada", async () => {
    render(<RuleEditor source={{ type: "rule", rule }} accounts={[summary.account]} categories={categories} household={household} onCancel={noop} onSubmit={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Tipo"), { target: { value: "transfer" } });
    fireEvent.change(screen.getByLabelText("Cada"), { target: { value: "" } });
    await pressAndRead("Desde");
  });

  it("a field with focus whose problem becomes another one announces the new message", async () => {
    render(<RuleEditor source={{ type: "rule", rule }} accounts={[summary.account]} categories={categories} household={household} onCancel={noop} onSubmit={vi.fn()} />);
    const every = screen.getByLabelText("Cada");
    fireEvent.change(every, { target: { value: "" } });
    await pressAndRead("Cada");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument(); // focus came and read it
    fireEvent.change(every, { target: { value: "x" } });
    expect(await screen.findByRole("alert")).toHaveTextContent("Valor no válido");
    expect(every).toHaveFocus();
  });

  it("Enter in the field that Rust refuses: its message is announced", async () => {
    render(<PostDialog occurrence={occurrence} candidates={{ status: "ok", items: [] }} onCancel={noop} onPost={() => Promise.reject(new ApiError("VALIDATION", "x", { amount: invalid }))} onLink={vi.fn()} />);
    const amount = screen.getByLabelText("Monto");
    act(() => amount.focus());
    fireEvent.submit(amount.closest("form")!);
    expect(await screen.findByRole("alert")).toHaveTextContent("Revisa este campo");
    expect(amount).toHaveFocus();
  });
});
