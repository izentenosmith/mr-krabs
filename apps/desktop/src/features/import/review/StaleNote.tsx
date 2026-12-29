import type { RefObject } from "react";
import type { UseQueryResult } from "@tanstack/react-query";

import { LoadError } from "@/components/LoadError";

import { RetryArea } from "../RetryArea";

/** Over data that is on screen and couldn't be read again: one "Reintentar" for all of it. `id` names it as a control's reason. */
export function StaleNote({ queries, id, primary }: { queries: UseQueryResult[]; id: string; primary: RefObject<HTMLButtonElement | null> }) {
  const [first] = queries;
  return (
    <RetryArea isBusy={queries.some((q) => q.isFetching)} primary={primary}>
      {first && (
        <div id={id}>
          <LoadError error={first.error} onRetry={() => queries.forEach((q) => void q.refetch())} />
        </div>
      )}
    </RetryArea>
  );
}
