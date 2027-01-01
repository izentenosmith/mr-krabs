import { QueryClient } from "@tanstack/react-query";

import { shouldRetry } from "@/lib/api-errors";

/**
 * Reads everything again; what is not on screen waits until it is. A read its screen froze
 * (`staleTime: Infinity`) stays: the user is deciding on that very list (MASTER §7.3 R9).
 */
export function rereadAll(qc: QueryClient) {
  void qc.invalidateQueries({ predicate: (q) => !q.observers.some((o) => o.options.staleTime === Infinity) });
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
