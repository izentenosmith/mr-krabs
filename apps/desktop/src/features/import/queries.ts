import type { QueryClient } from "@tanstack/react-query";
import { api } from "@mr-krabs/api-client";

import { mappingsQuery, profilesQuery } from "@/features/rules/queries";

export const importsKey = ["import"] as const;
export const importsQuery = { queryKey: [...importsKey, "list"] as const, queryFn: () => api.import.list() };
export const importQuery = (id: string) => ({ queryKey: [...importsKey, "get", id] as const, queryFn: () => api.import.get(id) });

/** After a review was prepared or discarded, or a format changed: the imports, the formats and what they remember. */
export const refreshImports = (qc: QueryClient) =>
  Promise.all([importsQuery, profilesQuery, mappingsQuery].map((q) => qc.invalidateQueries({ queryKey: q.queryKey })));
