import { infiniteQueryOptions, type QueryClient } from "@tanstack/react-query";
import { api, type ImportBatchDto, type ImportFilter, type ImportRowDto, type Page } from "@mr-krabs/api-client";

import { importsKey } from "../queries";

/** As the bindings will have them once Rust sends the fields of DEC-559 and N-552. */
export type Row = ImportRowDto & { canRestore: boolean; isNotMovement: boolean; restCount: number | null };
export type Batch = ImportBatchDto & { totalsExcludePayments: boolean };

/** In the order they are shown. */
export const FILTERS = ["unresolved", "duplicates", "transfers", "errors", "all"] as const satisfies readonly ImportFilter[];

/** The most Rust gives at once: a jump to the last of 20,000 rows then takes 40 answers. */
const PAGE = 500;

const readRows = async (batchId: string, filter: ImportFilter, cursor: string | null) =>
  (await api.import.rows({ batchId, filter, cursor: cursor ?? undefined, limit: PAGE })) as Page<Row>;

const rowsKey = (batchId: string) => [...importsKey, "rows", batchId] as const;
export const rowsQuery = (batchId: string, filter: ImportFilter) =>
  infiniteQueryOptions({
    queryKey: [...rowsKey(batchId), filter] as const,
    queryFn: ({ pageParam }) => readRows(batchId, filter, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.nextCursor,
  });

export const unknownQuery = (batchId: string) => ({
  queryKey: [...importsKey, "unknown", batchId] as const,
  queryFn: () => api.import.unknownCategories(batchId),
});

/** After a change to its rows. The filter on screen keeps its rows until the new ones arrive; another one never shows old ones. */
export function refreshReview(qc: QueryClient, batchId: string) {
  qc.removeQueries({ queryKey: rowsKey(batchId), type: "inactive" });
  return Promise.all([rowsKey(batchId), unknownQuery(batchId).queryKey].map((queryKey) => qc.invalidateQueries({ queryKey })));
}

/** The first unresolved row of the file after `line`, going back to the start; `undefined` with none. */
export async function nextUnresolved(batchId: string, line = 0): Promise<Row | undefined> {
  let first: Row | undefined;
  let cursor: string | null = null;
  do {
    const page: Page<Row> = await readRows(batchId, "unresolved", cursor);
    first ??= page.items[0];
    const next = page.items.find((r) => r.line > line);
    if (next) return next;
    cursor = page.nextCursor;
  } while (cursor);
  return first;
}
