import { useMemo } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, ApiError, type RuleDto, type RuleInput } from "@mr-krabs/api-client";

import { accountsKey } from "@/features/accounts/queries";
import { categoryTreeQuery } from "@/features/categories/queries";

import { ruleNames } from "./names";

export const rulesQuery = { queryKey: ["rule", "list"] as const, queryFn: () => api.rule.list() };
export const mappingsQuery = { queryKey: ["importMapping", "list"] as const, queryFn: () => api.importMapping.list() };
export const profilesQuery = { queryKey: ["importProfile", "list"] as const, queryFn: () => api.importProfile.list() };
export const ignoredQuery = { queryKey: ["suggestion", "ignored"] as const, queryFn: () => api.suggestion.ignoredList() };

/**
 * `rule_save` replaces the whole rule, so a write of a stored one waits for the one before and
 * is given the rule as Rust has it now, for what the user didn't set. A form also gives `opened`.
 */
export function useRewriteRule() {
  return useMutation({
    scope: { id: "rule_save" },
    mutationFn: async ({ id, input, opened }: { id: string; input: (now: RuleDto) => RuleInput; opened?: (now: RuleDto) => RuleInput }) => {
      const now = (await api.rule.list()).find((r) => r.id === id);
      if (!now) throw new ApiError("NOT_FOUND", "no rule has this id");
      return opened ? api.rule.save(input(now), opened(now)) : api.rule.save(input(now));
    },
  }).mutateAsync;
}

/** Every account this Mac knows, archived ones included: a rule may still name one. */
const allAccountsQuery = {
  queryKey: [...accountsKey, "list", { includeArchived: true, view: "combined" }] as const,
  queryFn: () => api.account.list({ view: "combined", includeArchived: true }),
};

/** The accounts and categories rules and remembered names refer to by id. */
export function useRuleData() {
  const { t } = useTranslation();
  const accountList = useQuery(allAccountsQuery);
  const tree = useQuery(categoryTreeQuery);
  const accounts = useMemo(() => accountList.data?.map((a) => a.account) ?? [], [accountList.data]);
  const categories = useMemo(() => tree.data ?? [], [tree.data]);
  const names = useMemo(() => ruleNames(t, accounts, categories), [t, accounts, categories]);
  return { accounts, categories, names, queries: [accountList, tree] };
}
