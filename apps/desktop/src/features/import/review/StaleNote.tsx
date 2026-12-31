import type { RefObject } from "react";
import type { UseQueryResult } from "@tanstack/react-query";

import { LoadError } from "@/components/LoadError";

import { RetryArea } from "../RetryArea";

/**
 * Over data that is on screen and couldn't be read again: one "Reintentar" for all of it. `id` names it as a control's reason.
 * `isBusy` while something without data yet is read again, which is no longer among the failed.
 */
export function StaleNote({ queries, isBusy, id, primary }: { queries: UseQueryResult[]; isBusy?: boolean; id: string; primary: RefObject<HTMLButtonElement | null> }) {
  const [first] = queries;
  return (
    <RetryArea isBusy={isBusy || queries.some((q) => q.isFetching)} primary={primary}>
      {first && (
        <div id={id}>
          <LoadError error={first.error} onRetry={() => queries.forEach((q) => void q.refetch())} />
        </div>
      )}
    </RetryArea>
  );
}
