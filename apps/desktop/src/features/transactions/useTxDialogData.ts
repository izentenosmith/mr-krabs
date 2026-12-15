import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type CategoryKind, type View } from "@mr-krabs/api-client";

import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";
import { isNotImplemented } from "@/lib/api-errors";

import { categoryOptions } from "./categoryOptions";
import type { CategoryOptions } from "./TxDialog";

// M1 has one member, so the combined view is everything (Q1); the lens switcher (M3) sets it.
const VIEW: View = "combined";

/** One kind's live category tree for the picker (REQ-13). */
export const treeQuery = (kind: CategoryKind) => ({
  queryKey: ["categories", "tree", kind] as const,
  queryFn: () => api.category.tree({ kind }),
});

/** A query that has never answered: pending, and no failure behind it (a refetch after a
 * failure is pending again in TanStack Query v5, but it has already answered once). */
export const firstLoad = (q: { isPending: boolean; errorUpdateCount: number }) =>
  q.isPending && q.errorUpdateCount === 0;

/**
 * What the transaction dialog needs, wherever it opens (Transacciones, the calendar's
 * quick-add): the household's accounts and the category picker's live trees.
 */
export function useTxDialogData() {
  const accounts = useQuery({
    // Same key and arguments as the accounts sidebar (S6), so both share one cache entry.
    queryKey: [...accountsKey, "list", { includeArchived: false }],
    queryFn: () => api.account.list({ view: VIEW, includeArchived: false }),
  });
  // The household's default budget mode for new installment plans (DEC-100 Q2); `undefined`
  // while unknown, so the dialog offers "Como en Ajustes" and sends none (#31, DEC-115).
  const settings = useQuery({ queryKey: ["settings"], queryFn: () => api.settings.get() });
  const expenseTree = useQuery(treeQuery("expense"));
  const incomeTree = useQuery(treeQuery("income"));
  const accountOptions = useMemo(() => accounts.data?.map((s) => s.account) ?? [], [accounts.data]);
  const categories = useMemo<CategoryOptions>(
    () => ({
      expense: expenseTree.data ? categoryOptions(expenseTree.data) : undefined,
      income: incomeTree.data ? categoryOptions(incomeTree.data) : undefined,
    }),
    [expenseTree.data, incomeTree.data],
  );
  const support = [accounts, expenseTree, incomeTree];
  return {
    accounts,
    accountOptions,
    budgetMode: settings.data?.budgetMode,
    categories,
    // The raw trees (archived nodes included), for naming a category by id.
    trees: { expense: expenseTree, income: incomeTree },
    // A dialog opens only once the trees have answered, so its category defaults and the
    // type-switch rule see the real lists (X-13 F2); a failed tree being fetched again is
    // unsettled too. A dialog already open stays (F32, DEC-64): CalendarPage keeps it.
    treesSettled: !expenseTree.isPending && !incomeTree.isPending,
    support,
    // A failure that leaves a select empty (not NOT_IMPLEMENTED, which isn't an error) shows
    // one alert; a failed refetch with the data still on hand changes nothing (F53).
    supportFailure: support.find((q) => q.isError && !q.data && !isNotImplemented(q.error)),
  };
}
