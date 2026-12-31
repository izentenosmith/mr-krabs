import type { QueryClient } from "@tanstack/react-query";
import { api, type ImportBatchDto, type ImportWorkbookDto } from "@mr-krabs/api-client";

import { categoryTreeQuery } from "@/features/categories/queries";
import { allAccountsQuery, mappingsQuery, profilesQuery } from "@/features/rules/queries";

export const importsKey = ["import"] as const;
export const importsQuery = { queryKey: [...importsKey, "list"] as const, queryFn: () => api.import.list() };
/** What only a workbook's review has: its rows, months and balances. */
export const workbookQuery = (id: string) => ({ queryKey: [...importsKey, "workbook", id] as const, queryFn: () => api.importWorkbook.get(id) });
export const importQuery = (id: string) => ({ queryKey: [...importsKey, "get", id] as const, queryFn: () => api.import.get(id) });

/** The changes to a review's rows that are being saved: with one, the review may have choices that no answer tells of yet. */
export const rowChangesKey = (id: string) => ["import_rows_change", id] as const;

/** The changes of the workbook's page that are being saved. */
export const bookChangesKey = (id: string) => ["import_workbook_update", id] as const;

/** Keeps what Rust just answered: a reading that began before it would bring the old counts back. */
export async function keepBatch(qc: QueryClient, batch: ImportBatchDto) {
  const { queryKey } = importQuery(batch.id);
  await qc.cancelQueries({ queryKey });
  qc.setQueryData(queryKey, batch);
  // A workbook has the batch in two answers: both say the same.
  qc.setQueryData<ImportWorkbookDto>(workbookQuery(batch.id).queryKey, (book) => book && { ...book, batch });
}

/** The last reading asked for of each review. */
const lastRead = new WeakMap<QueryClient, Map<string, Promise<ImportBatchDto>>>();

/**
 * The review as it is now, not as a reading under way found it. That one is cancelled, and React Query ends it with the
 * copy it had: when two ask at once, the first takes the last one's answer.
 */
export async function readAgain(qc: QueryClient, id: string) {
  const reads = lastRead.get(qc) ?? new Map<string, Promise<ImportBatchDto>>();
  lastRead.set(qc, reads);
  const read = async () => {
    await qc.cancelQueries({ queryKey: importQuery(id).queryKey });
    return qc.fetchQuery({ ...importQuery(id), staleTime: 0, retry: false });
  };
  let mine = read();
  reads.set(id, mine);
  for (;;) {
    await mine.catch(() => {});
    const last = reads.get(id) ?? mine;
    if (last === mine) return mine;
    mine = last;
  }
}

/** What the workbook's page shows, as it is now; whatever can't be read, the page says it. */
export const readBookAgain = (qc: QueryClient, id: string) =>
  Promise.all(
    [workbookQuery(id), allAccountsQuery, categoryTreeQuery].map(async (query) => {
      await qc.cancelQueries({ queryKey: query.queryKey });
      await qc.fetchQuery<unknown>({ ...query, staleTime: 0, retry: false }).catch(() => {});
    }),
  );

/** After a review was prepared or discarded, or a format changed: the imports, the formats and what they remember. */
export const refreshImports = (qc: QueryClient) =>
  Promise.all([importsQuery, profilesQuery, mappingsQuery].map((q) => qc.invalidateQueries({ queryKey: q.queryKey })));

/** After one that another window ran: those, and every review, which it may have prepared again. */
export const refreshReviews = (qc: QueryClient) => Promise.all([refreshImports(qc), qc.invalidateQueries({ queryKey: importsKey })]);
