import { useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import type { ImportFilter, ImportRowDto } from "@mr-krabs/api-client";

import { rowsQuery } from "./queries";

const NO_ROWS: ImportRowDto[] = [];

/**
 * The rows of one filter. Rust pages them, so a review of 20,000 opens with one answer; `need`
 * asks for the pages up to a place in the list, one at a time.
 */
export function useReviewRows(batchId: string, filter: ImportFilter, total: number) {
  const query = useInfiniteQuery(rowsQuery(batchId, filter));
  const rows = useMemo(() => query.data?.pages.flatMap((p) => p.items) ?? NO_ROWS, [query.data]);
  const { hasNextPage, isFetching, isError, fetchNextPage } = query;
  const [needed, setNeeded] = useState<{ filter: ImportFilter; index: number }>({ filter, index: 0 });
  if (needed.filter !== filter) setNeeded({ filter, index: 0 });
  const upTo = needed.index;
  // After an error the user says when to go on: another page would end it, with the old rows still there.
  useEffect(() => {
    if (upTo >= rows.length && hasNextPage && !isFetching && !isError) void fetchNextPage();
  }, [upTo, rows.length, hasNextPage, isFetching, isError, fetchNextPage]);
  /** All of them, for what has to look at each one. Refuses with the error of the page that failed. */
  const readAll = async () => {
    let read: Pick<typeof query, "data" | "error" | "hasNextPage" | "isError" | "fetchNextPage"> = query;
    while (read.hasNextPage) {
      read = await read.fetchNextPage({ cancelRefetch: false });
      if (read.isError) throw read.error;
    }
    return read.data?.pages.flatMap((p) => p.items) ?? NO_ROWS;
  };
  return {
    query,
    readAll,
    rows,
    /** Rows still on their way: they keep their place in the table. */
    missing: hasNextPage ? Math.max(1, total - rows.length) : 0,
    need: (index: number) => {
      if (index !== upTo) setNeeded({ filter, index });
    },
  };
}
