import { describe, expect, it, vi } from "vitest";
import {
  ApiError,
  createApi,
  type AccountInput,
  type BudgetCopyInput,
  type Invoke,
  type NewTxInput,
} from "./index";

/** Records every invoke call; answers like a core stub that is not built yet. */
function recorder() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const invoke = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    calls.push([command, args]);
    throw ApiError.from({ code: "NOT_IMPLEMENTED", message: `${command} is not implemented yet`, fields: null });
  }) as unknown as Invoke;
  return { calls, api: createApi(invoke) };
}

const money = { amount: "27.990", currency: "CLP" };
const expense = {
  type: "expense" as const,
  accountId: "a",
  categoryId: "c",
  amount: money,
  date: "2026-11-21",
};
const account = { name: "Cuenta", kind: "checking" as const, currency: "CLP" };

describe("createApi exposes every M1 command", () => {
  it("sends the catalogue name and the Tauri argument keys", async () => {
    const { calls, api } = recorder();
    const all = [
      api.app.bootstrap(),
      api.household.create({ name: "Casa", myName: "Yo", baseCurrency: "CLP" }),
      api.settings.get(),
      api.account.list({ view: "combined" }),
      api.account.get("a"),
      api.account.create(account),
      api.account.update("a", account),
      api.account.archive("a"),
      api.account.unarchive("a"),
      api.tx.create(expense),
      api.tx.get("t"),
      api.tx.list({ view: "household", accountId: "a", limit: 500 }),
      api.tx.update("t", expense),
      api.tx.delete("t"),
      api.tx.restore("t"),
    ];
    const results = await Promise.allSettled(all);
    expect(results.every((r) => r.status === "rejected")).toBe(true);
    expect(calls).toEqual([
      ["app_bootstrap", undefined],
      ["household_create", { input: { name: "Casa", myName: "Yo", baseCurrency: "CLP" } }],
      ["settings_get", undefined],
      ["account_list", { query: { view: "combined" } }],
      ["account_get", { id: "a" }],
      ["account_create", { input: account }],
      ["account_update", { id: "a", input: account }],
      ["account_archive", { id: "a" }],
      ["account_unarchive", { id: "a" }],
      ["tx_create", { input: expense }],
      ["tx_get", { id: "t" }],
      ["tx_list", { query: { view: "household", accountId: "a", limit: 500 } }],
      ["tx_update", { id: "t", input: expense }],
      ["tx_delete", { id: "t" }],
      ["tx_restore", { id: "t" }],
    ]);
  });

  it("surfaces NOT_IMPLEMENTED as an ApiError", async () => {
    const { api } = recorder();
    await expect(api.tx.list({ view: "combined" })).rejects.toMatchObject({
      name: "ApiError",
      code: "NOT_IMPLEMENTED",
    });
  });
});

describe("category_tree (S4, DEC-13)", () => {
  it("createApi().category.tree sends category_tree with the query", async () => {
    const { calls, api } = recorder();
    await expect(api.category.tree({ kind: "expense" })).rejects.toMatchObject({ code: "NOT_IMPLEMENTED" });
    await expect(api.category.tree({})).rejects.toMatchObject({ code: "NOT_IMPLEMENTED" });
    expect(calls).toEqual([
      ["category_tree", { query: { kind: "expense" } }],
      ["category_tree", { query: {} }],
    ]);
  });
});

describe("M2 commands (C0, DEC-30)", () => {
  it("createApi sends every M2 catalogue name with the Tauri argument keys", async () => {
    const { calls, api } = recorder();
    const budget = { period: "2026-11", categoryId: "c", scope: "household" as const, amount: "150.000" };
    const all = [
      api.category.create({ kind: "expense", name: "Cine" }),
      api.category.update({ id: "c", name: "Cine" }),
      api.category.move({ id: "c", parentId: "p", index: 0 }),
      api.category.archive({ id: "c", archived: true }),
      api.category.delete({ id: "c", mergeIntoId: "d" }),
      api.budget.set(budget),
      api.budget.copyMonth({ from: "2026-10", to: "2026-11" }),
      api.budget.matrix({ year: 2026, view: "combined" }),
      api.report.monthCalendar({ month: "2026-11", view: "household" }),
      api.report.cashFlow({ from: "2026-01", to: "2026-11", view: "combined" }),
      api.report.spending({ from: "2026-11", to: "2026-11", view: "personal" }),
      api.tx.list({ view: "combined", categoryId: "c" }),
    ];
    const results = await Promise.allSettled(all);
    expect(results.every((r) => r.status === "rejected")).toBe(true);
    expect(calls).toEqual([
      ["category_create", { input: { kind: "expense", name: "Cine" } }],
      ["category_update", { input: { id: "c", name: "Cine" } }],
      ["category_move", { input: { id: "c", parentId: "p", index: 0 } }],
      ["category_archive", { input: { id: "c", archived: true } }],
      ["category_delete", { input: { id: "c", mergeIntoId: "d" } }],
      ["budget_set", { input: budget }],
      ["budget_copy_month", { input: { from: "2026-10", to: "2026-11" } }],
      ["budget_matrix", { query: { year: 2026, view: "combined" } }],
      ["report_month_calendar", { query: { month: "2026-11", view: "household" } }],
      ["report_cash_flow", { query: { from: "2026-01", to: "2026-11", view: "combined" } }],
      ["report_spending", { query: { from: "2026-11", to: "2026-11", view: "personal" } }],
      ["tx_list", { query: { view: "combined", categoryId: "c" } }],
    ]);
  });
});

describe("M4 commands (C0, REQ-35)", () => {
  it("createApi sends every M4 catalogue name with the Tauri argument keys", async () => {
    const { calls, api } = recorder();
    const clp = (amount: string) => ({ amount, currency: "CLP" });
    const rule = {
      name: "Luz",
      kind: "bill" as const,
      template: { type: "expense" as const, accountId: "a", categoryId: "c" },
      recurrence: { freq: "monthly" as const, interval: 1, monthDay: -1 },
      startDate: "2026-12-31",
      amount: { mode: "approximate" as const, amount: clp("35.000"), tolerancePct: 10 },
    };
    const occurrence = { ruleId: "r", occurrenceDate: "2026-12-31" };
    const preview = {
      accountId: "a",
      price: clp("300.000"),
      installments: 3,
      installmentAmount: clp("105.000"),
      firstDueMonth: "2027-01",
    };
    const rate = { base: "USD", quote: "CLP", date: "2026-12-05", rate: "950,12" };
    const csv = { path: "/tmp/dolar.csv", base: "USD", quote: "CLP", overwrite: false };
    const all = [
      api.settings.update({ budgetMode: "at_purchase" }),
      api.card.summary({ accountId: "a" }),
      api.installment.preview(preview),
      api.recurring.list(),
      api.recurring.upsert(rule),
      api.recurring.delete("r"),
      api.recurring.post({ ...occurrence, amount: clp("36.200") }),
      api.recurring.skip(occurrence),
      api.recurring.link({ ...occurrence, entryId: "t" }),
      api.recurring.candidates(occurrence),
      api.recurring.sinceLastRun(),
      api.recurring.detect({}),
      api.recurring.dismiss({ key: "k" }),
      api.report.upcoming({ days: 30 }),
      api.report.netWorth({ from: "2026-01", to: "2026-12", view: "combined" }),
      api.fx.list({ base: "USD" }),
      api.fx.upsert(rate),
      api.fx.delete("x"),
      api.fx.importCsv(csv),
    ];
    const results = await Promise.allSettled(all);
    expect(results.every((r) => r.status === "rejected")).toBe(true);
    expect(calls).toEqual([
      ["settings_update", { input: { budgetMode: "at_purchase" } }],
      ["card_summary", { query: { accountId: "a" } }],
      ["installment_plan_preview", { input: preview }],
      ["recurring_list", undefined],
      ["recurring_upsert", { input: rule }],
      ["recurring_delete", { id: "r" }],
      ["recurring_post", { input: { ...occurrence, amount: clp("36.200") } }],
      ["recurring_skip", { input: occurrence }],
      ["recurring_link", { input: { ...occurrence, entryId: "t" } }],
      ["recurring_candidates", { input: occurrence }],
      ["recurring_since_last_run", undefined],
      ["recurring_detect", { query: {} }],
      ["recurring_dismiss", { input: { key: "k" } }],
      ["report_upcoming", { query: { days: 30 } }],
      ["report_net_worth", { query: { from: "2026-01", to: "2026-12", view: "combined" } }],
      ["fx_rate_list", { query: { base: "USD" } }],
      ["fx_rate_upsert", { input: rate }],
      ["fx_rate_delete", { id: "x" }],
      ["fx_rate_import_csv", { input: csv }],
    ]);
  });

  it("types the M4 transaction inputs and card fields", async () => {
    const { calls, api } = recorder();
    const clp = (amount: string) => ({ amount, currency: "CLP" });
    const cuotas = {
      type: "installment_purchase" as const,
      accountId: "card",
      categoryId: "c",
      price: clp("300.000"),
      installments: 3,
      installmentAmount: clp("105.000"),
      interestCategoryId: "i",
      firstDueMonth: "2027-01",
      date: "2026-12-01",
    };
    const exchange = {
      type: "fx_exchange" as const,
      fromAccountId: "a",
      fromAmount: clp("950.000"),
      toAccountId: "usd",
      toAmount: { amount: "1.000", currency: "USD" },
      date: "2026-12-01",
    };
    const unlink = { ...expense, recurringLink: { ruleId: null } };
    const card = { ...account, kind: "credit_card" as const, creditLimit: clp("2.000.000"), statementDay: 25, dueDay: 5 };
    await Promise.allSettled([
      api.tx.create(cuotas),
      api.tx.create(exchange),
      api.tx.update("t", unlink),
      api.account.create(card),
    ]);
    expect(calls).toEqual([
      ["tx_create", { input: cuotas }],
      ["tx_create", { input: exchange }],
      ["tx_update", { id: "t", input: unlink }],
      ["account_create", { input: card }],
    ]);
  });
});

describe("M3 commands (C0, REQ-200)", () => {
  it("createApi sends every M3 catalogue name with the Tauri argument keys", async () => {
    const { calls, api } = recorder();
    const clp = (amount: string) => ({ amount, currency: "CLP" });
    const split = {
      mode: "percent" as const,
      parts: [
        { memberId: "m", value: "60" },
        { participantId: "p", value: "20" },
        { newParticipantName: "Ana", value: "20" },
      ],
    };
    const preview = { accountId: "a", amount: clp("15.000"), split };
    const settlement = {
      fromAccountId: "a",
      toAccountId: "b",
      amount: clp("7.500"),
      date: "2026-12-21",
    };
    const reimbursement = {
      participantId: "p",
      shareIds: ["s1", "s2"],
      toAccountId: "a",
      date: "2026-12-21",
    };
    const all = [
      api.member.add({ displayName: "Pareja", color: "member_b" }),
      api.member.update({ id: "m", color: "member_a" }),
      api.split.preview(preview),
      api.participant.list(),
      api.participant.rename({ id: "p", name: "Ana María" }),
      api.settleUp.summary(),
      api.settlement.create(settlement),
      api.reimbursement.create(reimbursement),
    ];
    const results = await Promise.allSettled(all);
    expect(results.every((r) => r.status === "rejected")).toBe(true);
    expect(calls).toEqual([
      ["member_add", { input: { displayName: "Pareja", color: "member_b" } }],
      ["member_update", { input: { id: "m", color: "member_a" } }],
      ["split_preview", { input: preview }],
      ["participant_list", undefined],
      ["participant_rename", { input: { id: "p", name: "Ana María" } }],
      ["settle_up_summary", undefined],
      ["settlement_create", { input: settlement }],
      ["reimbursement_create", { input: reimbursement }],
    ]);
  });

  it("types the M3 fields on existing inputs", async () => {
    const { calls, api } = recorder();
    const split = { mode: "equal" as const, parts: [{ memberId: "m1" }, { memberId: "m2" }] };
    // `satisfies` on literals: a field missing from the bindings fails the typecheck (F7).
    const shared = { ...expense, split } satisfies NewTxInput;
    const attributed = { ...expense, attributedMemberId: "m1" } satisfies NewTxInput;
    const owned = { ...account, scope: "personal", ownerMemberId: "m2" } satisfies AccountInput;
    // C0b (X-200 c, d).
    const sharedInstallment = {
      type: "installment_purchase",
      accountId: "c",
      categoryId: "k",
      price: { amount: "12.000", currency: "CLP" },
      installments: 3,
      installmentAmount: { amount: "4.000", currency: "CLP" },
      date: "2026-12-01",
      split,
    } satisfies NewTxInput;
    const lensCopy = { from: "2026-11", to: "2026-12", view: "personal" } satisfies BudgetCopyInput;
    await Promise.allSettled([
      api.tx.create(shared),
      api.tx.update("t", attributed),
      api.account.create(owned),
      api.tx.list({ view: "combined", memberId: "m1" }),
      api.report.spending({ from: "2026-12", to: "2026-12", view: "combined", memberId: "m1" }),
      api.report.upcoming({ days: 30, view: "personal" }),
      api.tx.create(sharedInstallment),
      api.budget.copyMonth(lensCopy),
    ]);
    expect(calls).toEqual([
      ["tx_create", { input: shared }],
      ["tx_update", { id: "t", input: attributed }],
      ["account_create", { input: owned }],
      ["tx_list", { query: { view: "combined", memberId: "m1" } }],
      [
        "report_spending",
        { query: { from: "2026-12", to: "2026-12", view: "combined", memberId: "m1" } },
      ],
      ["report_upcoming", { query: { days: 30, view: "personal" } }],
      ["tx_create", { input: sharedInstallment }],
      ["budget_copy_month", { input: lensCopy }],
    ]);
  });
});

describe("ApiError fields", () => {
  it("keeps field errors for forms", () => {
    const e = ApiError.from({
      code: "CURRENCY_MISMATCH",
      message: "USD amount on a CLP account",
      fields: { amount: "errors.field.currencyMismatch" },
    });
    expect(e.code).toBe("CURRENCY_MISMATCH");
    expect(e.fields).toEqual({ amount: "errors.field.currencyMismatch" });
  });

  it("is null when the error has none", () => {
    expect(ApiError.from({ code: "VALIDATION", message: "x", fields: null }).fields).toBeNull();
    expect(ApiError.from({ code: "NOT_FOUND", message: "nope" }).fields).toBeNull();
  });
});

describe("M9 commands (B1, REQ-903–905)", () => {
  it("createApi sends backup_create and backup_restore with the Tauri argument keys", async () => {
    const { calls, api } = recorder();
    const create = { folder: "/Users/x/Respaldos", passphrase: "ocho car" };
    const restore = { path: "/Users/x/Respaldos/mrkrabs-20261222-130000.mrkbackup", passphrase: "x" };
    const results = await Promise.allSettled([api.backup.create(create), api.backup.restore(restore)]);
    expect(results.every((r) => r.status === "rejected")).toBe(true);
    expect(calls).toEqual([
      ["backup_create", { input: create }],
      ["backup_restore", { input: restore }],
    ]);
  });
});

describe("createApi sends what an edit form opened with (REQ-720)", () => {
  it("next to the input, as `opened`", async () => {
    const { calls, api } = recorder();
    const opened = { ...account, name: "Antes" };
    const before = { ...expense, memo: "antes" };
    const details = { id: "t", date: "2026-11-21", description: "Feria", memo: "", categoryId: "c" };
    const bill = {
      name: "Arriendo",
      kind: "bill" as const,
      template: { type: "expense" as const, accountId: "a", categoryId: "c" },
      recurrence: { freq: "monthly" as const, interval: 1, monthDay: 5 },
      startDate: "2027-01-05",
      windowDays: 0,
      amount: { mode: "exact" as const, amount: money },
    };
    const rule = { name: "Ferias", isEnabled: true, scope: "household" as const, conditions: [], actions: [] };
    await Promise.allSettled([
      api.account.update("a", account, opened),
      api.tx.update("t", expense, before),
      api.tx.editDetails(details, { ...details, memo: "antes" }),
      api.recurring.upsert(bill, { ...bill, name: "Antes" }),
      api.rule.save(rule, { ...rule, name: "Antes" }),
    ]);
    expect(calls).toEqual([
      ["account_update", { id: "a", input: account, opened }],
      ["tx_update", { id: "t", input: expense, opened: before }],
      ["tx_edit_details", { input: details, opened: { ...details, memo: "antes" } }],
      ["recurring_upsert", { input: bill, opened: { ...bill, name: "Antes" } }],
      ["rule_save", { input: rule, opened: { ...rule, name: "Antes" } }],
    ]);
  });
});
