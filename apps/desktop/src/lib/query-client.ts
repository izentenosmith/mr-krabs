import { QueryClient } from "@tanstack/react-query";

import { shouldRetry } from "@/lib/api-errors";

/** The app's QueryClient (main.tsx), and tests that need its policy use the same one (#31 F51). */
export function createAppQueryClient() {
  return new QueryClient({ defaultOptions: { queries: { retry: shouldRetry } } });
}
