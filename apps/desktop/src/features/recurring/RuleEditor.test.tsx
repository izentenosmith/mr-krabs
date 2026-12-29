import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { AccountDto, MemberDto, RecurringRuleDto, RuleSplitDto } from "@mr-krabs/api-client";

import type { HouseholdState } from "@/features/transactions/TxDialog";
import { percent } from "@/test/percent";

import { RuleEditor } from "./RuleEditor";

const card: AccountDto = {
  id: "pa",
  name: "Visa Ana",
  kind: "credit_card",
  currency: "CLP",
  scope: "personal",
  ownerMemberId: "m-1",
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
const ana: MemberDto = { id: "m-1", displayName: "Ana Prueba", color: "member_a" };
const pedro: MemberDto = { id: "m-2", displayName: "Pedro Prueba", color: "member_b" };
const split: RuleSplitDto = {
  mode: "percent",
  parts: [
    { memberId: "m-1", participantId: null, participantName: null, weight: percent(6000, "60,0 %"), weightText: "60" },
    { memberId: "m-2", participantId: null, participantName: null, weight: percent(4000, "40,0 %"), weightText: "40" },
  ],
};
const rule = (over: Partial<RecurringRuleDto> = {}): RecurringRuleDto => ({
  id: "r-rent",
  name: "Arriendo",
  kind: "bill",
  template: { type: "expense", accountId: "pa", accountName: "Visa Ana", categoryId: "cat-house", categoryName: "Vivienda" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
  nextDate: "2026-11-05",
  windowDays: 0,
  amount: { mode: "exact", amount: { minor: "650000", currency: "CLP", display: "$650.000" } },
  currency: "CLP",
  description: "Arriendo",
  lastPaid: null,
  split: null,
  ...over,
});

function renderEditor(r: RecurringRuleDto, household: HouseholdState) {
  const onSubmit = vi.fn().mockResolvedValue(undefined);
  render(
    <RuleEditor
      source={{ type: "rule", rule: r }}
      accounts={[card]}
      categories={{ expense: [{ id: "cat-house", name: "Vivienda" }], income: [] }}
      household={household}
      onCancel={() => {}}
      onSubmit={onSubmit}
    />,
  );
  const dialog = within(screen.getByRole("dialog"));
  fireEvent.change(dialog.getByRole("textbox", { name: "Nombre" }), { target: { value: "Arriendo depto" } });
  fireEvent.click(dialog.getByRole("button", { name: "Guardar" }));
  return { dialog, onSubmit };
}

// R1 F1: a shared rule's split is never dropped by a save made before the members are known.
describe("editing a shared rule before the members load", () => {
  it("waits while the members are pending: nothing is sent", async () => {
    const { onSubmit } = renderEditor(rule({ split }), { status: "pending" });
    await new Promise((r) => setTimeout(r, 50));
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("offers a retry when they failed, and still sends nothing", async () => {
    const retry = vi.fn();
    const { dialog, onSubmit } = renderEditor(rule({ split }), { status: "error", retry });
    await new Promise((r) => setTimeout(r, 50));
    expect(onSubmit).not.toHaveBeenCalled();
    expect(dialog.getByText("No se pudieron cargar los miembros.")).toBeInTheDocument();
    fireEvent.click(dialog.getByRole("button", { name: "Reintentar" }));
    expect(retry).toHaveBeenCalled();
  });

  it("saves an unshared rule meanwhile, and a shared one with its split once they load", async () => {
    const unshared = renderEditor(rule(), { status: "pending" });
    await waitFor(() => expect(unshared.onSubmit).toHaveBeenCalled());
    expect(unshared.onSubmit.mock.calls[0]![0].split ?? null).toBeNull();
    cleanup();
    const shared = renderEditor(rule({ split }), { status: "ready", members: [ana, pedro], participants: [] });
    await waitFor(() => expect(shared.onSubmit).toHaveBeenCalled());
    expect(shared.onSubmit.mock.calls[0]![0].split).toEqual({
      mode: "percent",
      parts: [
        { memberId: "m-1", value: "60" },
        { memberId: "m-2", value: "40" },
      ],
    });
  });
});

// R1 F14: members that answer after the editor opened still get their stored values back.
describe("members that load after the editor opened", () => {
  it("restore their stored weights when Porcentaje is chosen again", async () => {
    const props = {
      source: { type: "rule" as const, rule: rule({ split }) },
      accounts: [card],
      categories: { expense: [{ id: "cat-house", name: "Vivienda" }], income: [] },
      onCancel: () => {},
      onSubmit: vi.fn().mockResolvedValue(undefined),
    };
    const { rerender } = render(<RuleEditor {...props} household={{ status: "pending" }} />);
    rerender(<RuleEditor {...props} household={{ status: "ready", members: [ana, pedro], participants: [] }} />);
    const parts = within(await screen.findByRole("group", { name: "Partes" }));
    const value = (name: string) => within(parts.getByRole("group", { name })).getByRole("textbox", { name: /^Porcentaje de / });
    expect(value("Pedro Prueba")).toHaveValue("40");
    fireEvent.click(parts.getByRole("radio", { name: "Partes iguales" }));
    fireEvent.click(parts.getByRole("radio", { name: "Porcentaje" }));
    expect(value("Ana Prueba")).toHaveValue("60");
    expect(value("Pedro Prueba")).toHaveValue("40");
  });
});

// R1 F16: a member who joined after the rule was saved holds 0 % in Porcentaje, so an unchanged
// save resends the stored weights instead of a part with no value (refused `valueRequired`).
describe("a stored percent split that leaves out a household member", () => {
  it("reopens with that member at 0 and saves the same weights", async () => {
    const withFriend: RuleSplitDto = {
      mode: "percent",
      parts: [
        { memberId: "m-1", participantId: null, participantName: null, weight: percent(8000, "80,0 %"), weightText: "80" },
        { memberId: null, participantId: "p-1", participantName: "Javiera Prueba", weight: percent(2000, "20,0 %"), weightText: "20" },
      ],
    };
    const { onSubmit } = renderEditor(rule({ split: withFriend }), { status: "ready", members: [ana, pedro], participants: [] });
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]![0].split).toEqual({
      mode: "percent",
      parts: [
        { memberId: "m-1", value: "80" },
        { memberId: "m-2", value: "0" },
        { participantId: "p-1", value: "20" },
      ],
    });
  });
});
