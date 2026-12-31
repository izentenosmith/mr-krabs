import { infiniteQueryOptions, type QueryClient } from "@tanstack/react-query";
import { api, type ImportFilter, type ImportRowDto, type ImportSides, type Page } from "@mr-krabs/api-client";

import { importsKey, workbookQuery } from "../queries";

/** In the order they are shown. */
export const FILTERS = ["unresolved", "duplicates", "transfers", "errors", "all"] as const satisfies readonly ImportFilter[];

/** The most Rust gives at once: a jump to the last of 20,000 rows then takes 40 answers. */
const PAGE = 500;

const readRows = (batchId: string, filter: ImportFilter, cursor: string | null) =>
  api.import.rows({ batchId, filter, cursor: cursor ?? undefined, limit: PAGE });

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

/** Every row with this name of the file takes the category. */
export const resolveName = (batchId: string, name: string, appliesTo: ImportSides, categoryId: string) =>
  api.import.resolveCategory({ batchId, name, appliesTo, target: { type: "category", categoryId } });

/** The rows of the filters that aren't on screen: another one never shows old ones. */
export const forgetRows = (qc: QueryClient, batchId: string) => qc.removeQueries({ queryKey: rowsKey(batchId), type: "inactive" });

/** The filter on screen keeps its rows until the new ones arrive. */
export function refreshRows(qc: QueryClient, batchId: string) {
  forgetRows(qc, batchId);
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
