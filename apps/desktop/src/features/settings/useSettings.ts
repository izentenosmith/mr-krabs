import { useQuery } from "@tanstack/react-query";
import { api } from "@mr-krabs/api-client";

export const settingsKey = ["settings"] as const;

/** The household's settings (`settings_get`): Ajustes, and every page that needs the base currency. */
export function useSettings() {
  return useQuery({ queryKey: settingsKey, queryFn: () => api.settings.get() });
}
