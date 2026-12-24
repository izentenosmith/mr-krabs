// #31 F8 + pages F36: after a write the list on screen keeps its pages (no jump); a list that
// isn't on screen is cut to its first page, so showing it again costs one tx_list call.
import { InfiniteQueryObserver, QueryClient } from "@tanstack/react-query";

import { refreshAfterTxWrite } from "./refresh";

function setup() {
  const qc = new QueryClient();
  const queryFn = vi.fn(async ({ pageParam }: { pageParam: string | null }) => ({
    items: [],
    nextCursor: pageParam === null ? "p2" : pageParam === "p2" ? "p3" : null,
  }));
  const options = (accountId: string) => ({
    queryKey: ["tx", "list", { accountId }],
    queryFn,
    initialPageParam: null as string | null,
    getNextPageParam: (last: { nextCursor: string | null }) => last.nextCursor,
    // Fresh, so mounting an observer doesn't refetch on its own: only the write does.
    staleTime: Infinity,
  });
  return { qc, queryFn, options };
}
const pagesOf = (qc: QueryClient, key: unknown[]) => qc.getQueryData<{ pages: unknown[] }>(key)?.pages.length;

it("keeps the on-screen list's pages and refetches them; cuts an off-screen list to one page", async () => {
  const { qc, queryFn, options } = setup();
  const shown = options("a1");
  const hidden = options("a2");
  await qc.fetchInfiniteQuery({ ...shown, pages: 3 });
  await qc.fetchInfiniteQuery({ ...hidden, pages: 3 });
  const unsubscribe = new InfiniteQueryObserver(qc, shown).subscribe(() => {});
  queryFn.mockClear();

  await refreshAfterTxWrite(qc);

  expect(pagesOf(qc, shown.queryKey)).toBe(3); // the user's place is kept
  expect(queryFn).toHaveBeenCalledTimes(3); // the shown list's 3 pages, refetched
  expect(pagesOf(qc, hidden.queryKey)).toBe(1);
  expect(qc.getQueryState(hidden.queryKey)?.isInvalidated).toBe(true);

  // Showing the hidden list again costs one call.
  queryFn.mockClear();
  const again = new InfiniteQueryObserver(qc, { ...hidden, staleTime: 0 }).subscribe(() => {});
  await vi.waitFor(() => expect(queryFn).toHaveBeenCalledTimes(1));
  unsubscribe();
  again();
});

it("invalidates balances and reports too", async () => {
  const { qc } = setup();
  qc.setQueryData(["accounts", "list", {}], []);
  qc.setQueryData(["report", "x"], {});
  await refreshAfterTxWrite(qc);
  expect(qc.getQueryState(["accounts", "list", {}])?.isInvalidated).toBe(true);
  expect(qc.getQueryState(["report", "x"])?.isInvalidated).toBe(true);
});

it("invalidates the recurring reads too: a write can pay an occurrence (R1 recurringLink, U2 F14)", async () => {
  const { qc } = setup();
  qc.setQueryData(["recurring", "sinceLastRun"], []);
  await refreshAfterTxWrite(qc);
  expect(qc.getQueryState(["recurring", "sinceLastRun"])?.isInvalidated).toBe(true);
});
