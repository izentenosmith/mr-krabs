import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type CategoryKind, type View } from "@mr-krabs/api-client";

import { accountsListQuery } from "@/features/accounts/queries";
import { useBootstrap } from "@/features/shell/bootstrap";
import { isNotImplemented } from "@/lib/api-errors";

import { categoryOptions } from "./categoryOptions";
import type { CategoryOptions, HouseholdState } from "./TxDialog";

/** While `participant_list` has no answer: one identity, so `household` stays memoized. */
const NO_PARTICIPANTS: never[] = [];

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
 * What the transaction dialog needs, wherever it opens: the accounts in `view` and the
 * category picker's live trees. Lens pages (Transacciones, Calendario) pass the lens; the
 * lens-independent ones (card pages, Recurrentes) keep `combined` (MASTER §5.1).
 */
export function useTxDialogData(view: View = "combined") {
  // Same key and arguments as the accounts sidebar (S6), so both share one cache entry.
  const accounts = useQuery(accountsListQuery(view));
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
  // M3: the members (Compartir, Pagó, Atribuir a) and the friends the split offers by name. A
  // failed `participant_list` offers no names; the combobox still takes a new one.
  const bootstrap = useBootstrap({ refetchOnMount: false });
  const participants = useQuery({ queryKey: ["participants"], queryFn: () => api.participant.list() });
  const household = useMemo<HouseholdState>(
    () =>
      bootstrap.data
        ? { status: "ready", members: bootstrap.data.members, participants: participants.data ?? NO_PARTICIPANTS }
        : bootstrap.isError
          ? { status: "error", retry: () => void bootstrap.refetch() }
          : { status: "pending" },
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `refetch` is stable per query
    [bootstrap.data, bootstrap.isError, participants.data],
  );
  const support = [accounts, expenseTree, incomeTree];
  return {
    accounts,
    household,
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
