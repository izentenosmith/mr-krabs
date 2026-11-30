// #31 F8: a write refetches one page of each loaded list, not every loaded page.
import { InfiniteQueryObserver, QueryClient } from "@tanstack/react-query";

import { refreshAfterTxWrite } from "./refresh";

it("cuts a loaded list back to its first page before refetching it", async () => {
  const qc = new QueryClient();
  const queryFn = vi.fn(async ({ pageParam }: { pageParam: string | null }) => ({
    items: [],
    nextCursor: pageParam === null ? "p2" : pageParam === "p2" ? "p3" : null,
  }));
  const options = {
    queryKey: ["tx", "list", { accountId: undefined }],
    queryFn,
    initialPageParam: null as string | null,
    getNextPageParam: (last: { nextCursor: string | null }) => last.nextCursor,
    // Fresh, so mounting the observer doesn't refetch on its own: only the write does.
    staleTime: Infinity,
  };
  await qc.fetchInfiniteQuery({ ...options, pages: 3 });
  const observer = new InfiniteQueryObserver(qc, options);
  const unsubscribe = observer.subscribe(() => {});
  expect(qc.getQueryData<{ pages: unknown[] }>(options.queryKey)?.pages).toHaveLength(3);
  queryFn.mockClear();

  qc.setQueryData(["report", "x"], {});
  await refreshAfterTxWrite(qc);

  expect(queryFn).toHaveBeenCalledTimes(1);
  expect(queryFn).toHaveBeenCalledWith(expect.objectContaining({ pageParam: null }));
  expect(qc.getQueryData<{ pages: unknown[] }>(options.queryKey)?.pages).toHaveLength(1);
  expect(qc.getQueryState(["report", "x"])?.isInvalidated).toBe(true);
  unsubscribe();
});
