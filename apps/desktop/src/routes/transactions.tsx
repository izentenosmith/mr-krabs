import { createRoute } from "@tanstack/react-router";

import { TransactionsPage, type TxFilter } from "@/features/transactions/TransactionsPage";
import { isDay, isMonth, isYear, monthBounds, yearBounds } from "@/lib/period";
import { appLayoutRoute } from "@/routes/tree";

/**
 * `/transactions` search: the account filter (F5) and a report drill-down (budget.md
 * "Drill-down"): `categoryId` (with descendants) and one period, `day`, `month` or `year`.
 */
export interface TransactionsSearch {
  accountId?: string;
  /** The member filter (pages/transactions.md "Member filter", DEC-201 Q6). */
  memberId?: string;
  categoryId?: string;
  day?: string;
  month?: string;
  year?: string;
  /** Opens that entry's dialog over the list (pages/transactions.md "Opening one entry by id"). */
  entryId?: string;
}

const text = (v: unknown) => (typeof v === "string" && v !== "" ? v : undefined);

/**
 * Keeps well-formed values only; Rust still validates what reaches it. Every key is set, as
 * `undefined` when dropped: the router merges the result over the raw search, so a key left
 * out would keep its raw (malformed) value.
 */
export function validateTransactionsSearch(search: Record<string, unknown>): TransactionsSearch {
  const out: TransactionsSearch = {
    accountId: undefined,
    memberId: undefined,
    categoryId: undefined,
    day: undefined,
    month: undefined,
    year: undefined,
    entryId: undefined,
  };
  const accountId = text(search.accountId);
  const categoryId = text(search.categoryId);
  if (accountId) out.accountId = accountId;
  const memberId = text(search.memberId);
  if (memberId) out.memberId = memberId;
  if (categoryId) out.categoryId = categoryId;
  const entryId = text(search.entryId);
  if (entryId) out.entryId = entryId;
  // One period: the most specific well-formed one.
  const day = text(search.day);
  const month = text(search.month);
  // The router reads `year=2026` as a number.
  const year = typeof search.year === "number" ? String(search.year) : text(search.year);
  if (day && isDay(day)) out.day = day;
  else if (month && isMonth(month)) out.month = month;
  else if (year && isYear(year)) out.year = year;
  return out;
}

/** The drill-down part of the search as a `tx_list` filter (dates from the period helper). */
export function filterOf(search: TransactionsSearch): TxFilter {
  const range = search.day
    ? { from: search.day, to: search.day }
    : search.month
      ? monthBounds(search.month)
      : search.year
        ? yearBounds(search.year)
        : {};
  return { ...(search.categoryId ? { categoryId: search.categoryId } : {}), ...range };
}

function TransactionsRoutePage() {
  const search = transactionsRoute.useSearch();
  const navigate = transactionsRoute.useNavigate();
  return (
    <TransactionsPage
      accountId={search.accountId}
      memberId={search.memberId}
      filter={filterOf(search)}
      drillDown={{ categoryId: search.categoryId, day: search.day, month: search.month, year: search.year }}
      onAccountIdChange={(id, options) =>
        void navigate({ search: (prev) => ({ ...prev, accountId: id }), replace: options?.replace })
      }
      onMemberIdChange={(id, options) =>
        void navigate({ search: (prev) => ({ ...prev, memberId: id }), replace: options?.replace })
      }
      // "Quitar filtro" clears the drill-down and the member, keeping the account filter.
      onClearDrillDown={() => void navigate({ search: (prev) => ({ accountId: prev.accountId }), replace: true })}
      entryId={search.entryId}
      onEntryDone={() => void navigate({ search: (prev) => ({ ...prev, entryId: undefined }), replace: true })}
    />
  );
}

/** `/transactions?accountId=<id>&categoryId=<id>&month=YYYY-MM`, inside the app shell. */
export const transactionsRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/transactions",
  validateSearch: validateTransactionsSearch,
  component: TransactionsRoutePage,
});
