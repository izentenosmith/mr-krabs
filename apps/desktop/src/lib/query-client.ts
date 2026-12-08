import { QueryClient } from "@tanstack/react-query";

import { shouldRetry } from "@/lib/api-errors";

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
