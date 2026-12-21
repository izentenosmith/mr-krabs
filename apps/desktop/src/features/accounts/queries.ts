import { api } from "@mr-krabs/api-client";

export const accountsKey = ["accounts"] as const;

/** The household's live accounts (the sidebar's default view, the dialogs' pickers). */
export const accountsListQuery = {
  queryKey: [...accountsKey, "list", { includeArchived: false }],
  queryFn: () => api.account.list({ view: "combined", includeArchived: false }),
};
