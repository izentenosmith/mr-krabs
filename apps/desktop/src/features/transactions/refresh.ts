import type { InfiniteData, QueryClient } from "@tanstack/react-query";
import type { Page, TxRowDto } from "@mr-krabs/api-client";

import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";

/** Every transaction list (one per filter). */
export const txListKey = ["tx", "list"] as const;

/**
 * After a transaction write: lists, details, balances and reports change. A loaded list is
 * cut back to its first page before it refetches, so a write costs one `tx_list` call, not
 * one per loaded page (#31 F8); scrolling loads the rest again.
 */
export function refreshAfterTxWrite(queryClient: QueryClient) {
  queryClient.setQueriesData<InfiniteData<Page<TxRowDto>, string | null>>({ queryKey: txListKey }, (data) =>
    data && data.pages.length > 1
      ? { pages: data.pages.slice(0, 1), pageParams: data.pageParams.slice(0, 1) }
      : data,
  );
  return Promise.all([
    queryClient.invalidateQueries({ queryKey: ["tx"] }),
    queryClient.invalidateQueries({ queryKey: accountsKey }),
    queryClient.invalidateQueries({ queryKey: ["report"] }),
  ]);
}
