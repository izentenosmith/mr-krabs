import { useQuery } from "@tanstack/react-query";
import { api, type MemberDto } from "@mr-krabs/api-client";

import { applyHouseholdLanguage } from "@/i18n/language";

export const bootstrapKey = ["app", "bootstrap"] as const;

/**
 * What the app needs at start; `household` is null until onboarding (BootstrapDto). A page
 * reading the shell's answer passes `{ refetchOnMount: false }`: the shell already asked.
 */
export function useBootstrap(options: { refetchOnMount?: boolean } = {}) {
  return useQuery({
    ...options,
    queryKey: bootstrapKey,
    queryFn: async () => {
      const boot = await api.app.bootstrap();
      // Before the data renders, so the shell's first paint is already in that language.
      if (boot.household) applyHouseholdLanguage(boot.settings?.locale ?? boot.household.locale);
      return boot;
    },
  });
}

export interface People {
  /** The household's members, me first. */
  members: MemberDto[];
  meId: string;
}

/** The household's members with me first (MASTER §5.1 Dueño); `undefined` until bootstrap answers. */
export function usePeople(): People | undefined {
  const boot = useBootstrap().data;
  const meId = boot?.me?.id;
  if (!meId) return undefined;
  const me = boot.members.filter((m) => m.id === meId);
  return { meId, members: [...me, ...boot.members.filter((m) => m.id !== meId)] };
}
