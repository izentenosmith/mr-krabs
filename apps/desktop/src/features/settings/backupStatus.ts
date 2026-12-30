import { api } from "@mr-krabs/api-client";

/** The last backup's day and whether a reminder is due: the Respaldo card and the notice (REQ-910). */
export const backupStatusQuery = {
  queryKey: ["backup", "status"] as const,
  queryFn: () => api.backup.status(),
};
