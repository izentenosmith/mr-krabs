import type { TFunction } from "i18next";
import type { AccountDto, CategoryNodeDto, MoneyDto } from "@mr-krabs/api-client";

import { parentOptions } from "@/features/categories/tree";

export interface Named {
  name: string;
  archived: boolean;
  /** An account that isn't fully shared with the user, or that this Mac doesn't have any more: a workbook doesn't take it. */
  ownerOnly?: boolean;
}

export interface RuleNames {
  account: (id: string) => Named;
  category: (id: string) => Named;
}

/** Names by id. A category under an archived one counts as archived, as in the pickers. */
export function ruleNames(t: TFunction, accounts: AccountDto[], tree: CategoryNodeDto[]): RuleNames {
  const byAccount = new Map(accounts.map((a) => [a.id, { name: a.name, archived: a.isArchived, ownerOnly: a.ownerOnly }]));
  const byCategory = new Map<string, Named>();
  const walk = (nodes: CategoryNodeDto[], above: boolean) => {
    for (const n of nodes) {
      const archived = above || n.isArchived;
      byCategory.set(n.id, { name: n.name, archived });
      walk(n.children, archived);
    }
  };
  walk(tree, false);
  return {
    account: (id) => byAccount.get(id) ?? { name: "—", archived: false, ownerOnly: byAccount.size > 0 },
    category: (id) => byCategory.get(id) ?? { name: t("tx.unknownCategory"), archived: false },
  };
}

/** The live categories of the given kinds, under "Gastos" and "Ingresos" when both are offered. */
export function categoryChoices(t: TFunction, tree: CategoryNodeDto[], kinds: readonly CategoryNodeDto["kind"][]) {
  return kinds.flatMap((kind) =>
    parentOptions(tree, kind).map((o) => ({
      ...o,
      group: kinds.length > 1 ? t(kind === "expense" ? "rules.form.expenses" : "rules.form.income") : undefined,
    })),
  );
}

/** What a picker shows for `named`: an archived one says so until the user picks another. */
export const choiceLabel = (t: TFunction, named: Named) =>
  named.archived ? t("rules.form.archivedOption", { name: named.name }) : named.name;

/** `options`, plus the current value first when it is not offered. */
export function withCurrent<O extends { value: string }>(t: TFunction, options: O[], value: string, named: (id: string) => Named) {
  if (value === "" || options.some((o) => o.value === value)) return options;
  return [{ value, label: choiceLabel(t, named(value)) }, ...options];
}

/** Rust formats both ends the same way, so the same amount is the same text. */
export const sameAmount = (a: MoneyDto, b: MoneyDto) => a.display === b.display && a.currency === b.currency;
