import type { QueryClient } from "@tanstack/react-query";
import { api, type ImportBatchDto } from "@mr-krabs/api-client";

import { mappingsQuery, profilesQuery } from "@/features/rules/queries";

export const importsKey = ["import"] as const;
export const importsQuery = { queryKey: [...importsKey, "list"] as const, queryFn: () => api.import.list() };
export const importQuery = (id: string) => ({ queryKey: [...importsKey, "get", id] as const, queryFn: () => api.import.get(id) });

/** Keeps what Rust just answered: a reading that began before it would bring the old counts back. */
export async function keepBatch(qc: QueryClient, batch: ImportBatchDto) {
  const { queryKey } = importQuery(batch.id);
  await qc.cancelQueries({ queryKey });
  qc.setQueryData(queryKey, batch);
}
/** The review as it is now, not as a reading under way found it. */
export async function readAgain(qc: QueryClient, id: string) {
  await qc.cancelQueries({ queryKey: importQuery(id).queryKey });
  return qc.fetchQuery({ ...importQuery(id), staleTime: 0, retry: false });
}

/** After a review was prepared or discarded, or a format changed: the imports, the formats and what they remember. */
export const refreshImports = (qc: QueryClient) =>
  Promise.all([importsQuery, profilesQuery, mappingsQuery].map((q) => qc.invalidateQueries({ queryKey: q.queryKey })));
