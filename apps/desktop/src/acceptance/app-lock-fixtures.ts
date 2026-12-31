// The app lock's acceptance tests (REQ-909): Rust as the page sees it, one level below `api`, so the
// tests know the commands and not the client's names. While locked it refuses everything but the two
// allowed commands, as Rust does. Synthetic data only.
// Types only from the client, and nothing that loads the app (`./harness` does): this module is loaded
// inside the client's mock, which the app would wait for.
import type { AccountSummaryDto, BootstrapDto, CalendarDto, CategoryNodeDto, ReportCategoryDto, TxDetailDto, TxRowDto } from "@mr-krabs/api-client";

import { monthBounds } from "@/lib/period";

type State = "unlocked" | "locked" | "asking" | "opening";
type Problem = "cancelled" | "notAnswering" | "tooNew" | "cannotOpen" | "openFailed";
export interface LockStatus {
  state: State;
  problem: Problem | null;
}
type Args = Record<string, unknown> | undefined;
type Answer = (args: Args) => unknown;

const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const checking: AccountSummaryDto = {
  account: {
    id: "a1", name: "Corriente Prueba", kind: "checking", currency: "CLP", scope: "household", ownerMemberId: null,
    visibility: "shared_full", institution: null, numberMask: null, isArchived: false, sortOrder: 0, creditLimit: null,
    statementDay: null, dueDay: null, linkedAccountId: null, systemRole: null,
  },
  balance: money("$1.234"),
};
const me = { id: "m-1", displayName: "Persona Prueba", color: null };
const boot: BootstrapDto = {
  household: { id: "h-1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
  members: [me],
  me,
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 3,
};
const row: TxRowDto = {
  id: "t1",
  date: "2026-11-20",
  kind: "expense",
  description: "Feria Inventada",
  accountId: "a1",
  accountName: "Corriente Prueba",
  categoryId: "c1",
  categoryName: "Comida",
  counterAccountId: null,
  counterAccountName: null,
  amount: money("−$45.990"),
  status: "cleared",
  installments: null,
  payerMemberId: null,
  attributedMemberId: null,
  isShared: false,
  myShare: null,
  isSettlement: false,
};
const detail: TxDetailDto = {
  id: "t1",
  kind: "expense",
  date: "2026-11-20",
  description: "Feria Inventada",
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
};
const food: CategoryNodeDto = { id: "c1", parentId: null, kind: "expense", name: "Comida", icon: null, isArchived: false, sortOrder: 0, children: [] };

function calendar(month: string): CalendarDto {
  const days = Array.from({ length: Number(monthBounds(month).to.slice(8)) }, () => money("$0"));
  const category = { id: "c1", parentId: null, depth: 0, kind: "expense", name: "Comida", isArchived: false, isGroup: false } as ReportCategoryDto;
  return {
    month, view: "combined", baseCurrency: "CLP", daysInMonth: days.length,
    rows: [{ category, days, total: money("$0") }], dayTotals: { expense: days, income: days }, excluded: [], converted: [],
  };
}

/** Everything the page can show of the household. */
export const PRIVATE = ["Corriente Prueba", "Feria Inventada", "45.990", "Comida", "Casa Prueba", "Persona Prueba"];

export const back = {
  status: { state: "unlocked", problem: null } as LockStatus,
  /** What macOS's dialog ends in. */
  unlock: (async () => {}) as () => Promise<void>,
  answers: {} as Record<string, Answer>,
  calls: [] as { command: string; args: Args }[],
};

/** The calls to the household's commands. */
export const asked = (command?: string) =>
  back.calls.filter((c) => (command ? c.command === command : !c.command.startsWith("lock_")));

export function resetBack() {
  back.status = { state: "unlocked", problem: null };
  back.unlock = async () => void (back.status = { state: "unlocked", problem: null });
  back.calls = [];
  const query = (args: Args) => args?.query as Record<string, string> | undefined;
  back.answers = {
    app_bootstrap: () => boot,
    settings_get: () => boot.settings,
    account_list: () => [checking],
    category_tree: (args) => (query(args)?.kind === "income" ? [] : [food]),
    tx_list: () => ({ items: [row], nextCursor: null }),
    tx_get: () => detail,
    tx_create: () => ({ ...detail, id: "t2" }),
    tx_delete: () => null,
    tx_restore: () => null,
    participant_list: () => [],
    recurring_list: () => [],
    recurring_detect: () => [],
    recurring_since_last_run: () => [],
    report_month_calendar: (args) => calendar(query(args)!.month!),
  };
}

/** Rejects with what the wire carries; the mock makes the client's error of it. */
export async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
  back.calls.push({ command, args });
  if (command === "lock_status") return { ...back.status };
  if (command === "lock_unlock") {
    await back.unlock();
    return { ...back.status };
  }
  if (back.status.state !== "unlocked") throw { code: "APP_LOCKED", message: "the app is locked" };
  const answer = back.answers[command];
  if (!answer) throw { code: "NOT_IMPLEMENTED", message: command };
  return answer(args);
}
