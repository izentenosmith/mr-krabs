import type { QueryClient } from "@tanstack/react-query";
import { act } from "@testing-library/react";

/** The partner's change reaches this Mac: every read is asked again, and its answer is on screen. */
export const arrives = (qc: QueryClient) =>
  act(async () => {
    await qc.invalidateQueries();
    await new Promise((resolve) => setTimeout(resolve, 0)); // TanStack tells its observers a turn later
  });
