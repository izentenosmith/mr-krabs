import { infiniteQueryOptions, type InfiniteData, type QueryClient } from "@tanstack/react-query";
import { api, type ImportFilter, type ImportRowDto, type ImportSides, type Page } from "@mr-krabs/api-client";

import { importsKey, workbookQuery } from "../queries";

/** In the order they are shown. */
export const FILTERS = ["unresolved", "duplicates", "transfers", "errors", "all"] as const satisfies readonly ImportFilter[];

/** What scrolling asks for at a time. */
const PAGE = 500;

const readRows = (batchId: string, filter: ImportFilter, cursor: string | null, limit = PAGE) =>
  api.import.rows({ batchId, filter, cursor: cursor ?? undefined, limit });

type Pages = InfiniteData<Page<ImportRowDto>, string | null>;

const rowsKey = (batchId: string) => [...importsKey, "rows", batchId] as const;
export const rowsQuery = (batchId: string, filter: ImportFilter) =>
  infiniteQueryOptions({
    queryKey: [...rowsKey(batchId), filter] as const,
    queryFn: ({ pageParam, client, queryKey }) => {
      // The first page is read again as long as it is now: `joinPages` may have made it longer.
      const length = pageParam === null ? (client.getQueryData<Pages>(queryKey)?.pages[0]?.items.length ?? 0) : 0;
      return readRows(batchId, filter, pageParam, Math.max(1, Math.ceil(length / PAGE)) * PAGE);
    },
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.nextCursor,
  });

export const unknownQuery = (batchId: string) => ({
  queryKey: [...importsKey, "unknown", batchId] as const,
  queryFn: () => api.import.unknownCategories(batchId),
});

/** Every row with this name of the file takes the category. */
export const resolveName = (batchId: string, name: string, appliesTo: ImportSides, categoryId: string) =>
  api.import.resolveCategory({ batchId, name, appliesTo, target: { type: "category", categoryId } });

/** The rows of the filters that aren't on screen: another one never shows old ones. */
export const forgetRows = (qc: QueryClient, batchId: string) => qc.removeQueries({ queryKey: rowsKey(batchId), type: "inactive" });

/**
 * The pages read so far as one, so that they are read again in one request: Rust works out the whole review for
 * each, and 40 of them in a row take longer than an edit may (DEC-505). `undefined` leaves them as they are.
 */
const joinPages = (read: Pages | undefined): Pages | undefined =>
  read && read.pages.length > 1 ? { pages: [{ items: read.pages.flatMap((p) => p.items), nextCursor: read.pages.at(-1)!.nextCursor }], pageParams: [null] } : undefined;

/** The filter on screen keeps its rows until the new ones arrive. */
export function refreshRows(qc: QueryClient, batchId: string) {
  forgetRows(qc, batchId);
  qc.setQueriesData<Pages>({ queryKey: rowsKey(batchId) }, joinPages);
  return Promise.all([rowsKey(batchId), unknownQuery(batchId).queryKey].map((queryKey) => qc.invalidateQueries({ queryKey })));
}

/** After a change to its rows. */
export const refreshReview = (qc: QueryClient, batchId: string) =>
  Promise.all([refreshRows(qc, batchId), qc.invalidateQueries({ queryKey: workbookQuery(batchId).queryKey })]);

/** The first unresolved row of the file after `line`, going back to the start; `undefined` with none. */
export async function nextUnresolved(batchId: string, line = 0): Promise<ImportRowDto | undefined> {
  let first: ImportRowDto | undefined;
  let cursor: string | null = null;
  do {
    const page: Page<ImportRowDto> = await readRows(batchId, "unresolved", cursor);
    first ??= page.items[0];
    const next = page.items.find((r) => r.line > line);
    if (next) return next;
    cursor = page.nextCursor;
  } while (cursor);
  return first;
}
