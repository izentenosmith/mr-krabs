import { QueryClient, type Query } from "@tanstack/react-query";

import { shouldRetry } from "@/lib/api-errors";

/**
 * Reads everything again; what is not on screen waits until it is. A read its screen froze
 * (`staleTime: Infinity`) stays, once it has an answer: the user is deciding on that very list (MASTER §7.3 R9).
 */
export function rereadAll(qc: QueryClient) {
  const isFrozen = (q: Query) => q.state.data !== undefined && q.observers.some((o) => o.options.staleTime === Infinity);
  void qc.invalidateQueries({ predicate: (q) => !isFrozen(q) });
}

/**
 * The app's QueryClient (main.tsx), and tests that need its policy use the same one (#31 F51).
 * The core is local (Tauri IPC, or the devserver in development), so being offline never
 * pauses a query or a save: networkMode "always" (X-32, DEC-69).
 */
export function createAppQueryClient() {
  return new QueryClient({
    defaultOptions: {
      queries: { retry: shouldRetry, networkMode: "always" },
      mutations: { networkMode: "always" },
    },
  });
}
