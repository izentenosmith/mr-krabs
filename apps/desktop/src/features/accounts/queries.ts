import { api, type View } from "@mr-krabs/api-client";

export const accountsKey = ["accounts"] as const;

/**
 * The live accounts in `view`: the lens's for the sidebar and the transaction dialog,
 * `combined` for lens-independent pickers (card pages, a card's USD section).
 */
export const accountsListQuery = (view: View) => ({
  queryKey: [...accountsKey, "list", { includeArchived: false, view }],
  queryFn: () => api.account.list({ view, includeArchived: false }),
});
