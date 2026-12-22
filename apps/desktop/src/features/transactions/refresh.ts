import type { InfiniteData, QueryClient } from "@tanstack/react-query";
import type { Page, TxRowDto } from "@mr-krabs/api-client";

import { accountsKey } from "@/features/accounts/queries";

/** Every transaction list (one per filter). */
export const txListKey = ["tx", "list"] as const;

/**
 * After a transaction write: lists, details, balances, reports, recurring reads and friends change. The
 * list on screen keeps its loaded pages, so the user keeps their place and the edited row stays
 * mounted; it refetches them. A list that isn't on screen is cut back to its first page, so it
 * costs one `tx_list` call when it is shown again, not one per page it had loaded (#31 F8).
 */
export function refreshAfterTxWrite(queryClient: QueryClient) {
  const offScreen = { queryKey: txListKey, predicate: (q: { getObserversCount: () => number }) => q.getObserversCount() === 0 };
  queryClient.setQueriesData<InfiniteData<Page<TxRowDto>, string | null>>(offScreen, (data) =>
    data && data.pages.length > 1
      ? { pages: data.pages.slice(0, 1), pageParams: data.pageParams.slice(0, 1) }
      : data,
  );
  return Promise.all([
    queryClient.invalidateQueries({ queryKey: ["tx"] }),
    queryClient.invalidateQueries({ queryKey: accountsKey }),
    queryClient.invalidateQueries({ queryKey: ["report"] }),
    // A card page's tiles and plans follow every write on the card (cards.md).
    queryClient.invalidateQueries({ queryKey: ["card"] }),
    // A write with `recurringLink` pays an occurrence: since last run and the banner follow (U2).
    queryClient.invalidateQueries({ queryKey: ["recurring"] }),
    // A split can create a friend (`newParticipantName`): the split editor offers them next.
    queryClient.invalidateQueries({ queryKey: ["participants"] }),
  ]);
}
