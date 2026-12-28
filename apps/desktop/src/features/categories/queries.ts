import { api } from "@mr-krabs/api-client";

export const categoryTreeKey = ["categories", "tree", "all"] as const;

/** Both kinds' trees, archived nodes included. */
export const categoryTreeQuery = { queryKey: categoryTreeKey, queryFn: () => api.category.tree({}) };
