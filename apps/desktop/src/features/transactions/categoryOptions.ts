import type { CategoryNodeDto, TxDetailDto } from "@mr-krabs/api-client";

import type { CategoryOption, CategoryOptions } from "./TxDialog";

const bySortOrder = (a: CategoryNodeDto, b: CategoryNodeDto) => a.sortOrder - b.sortOrder;
const live = (nodes: CategoryNodeDto[]) => nodes.filter((n) => !n.isArchived).sort(bySortOrder);

/**
 * The picker's options for one kind's live tree (REQ-13): a root with live children is a
 * group whose first option is the root itself (any category takes transactions, FR-BU-01,
 * DEC-55), then its descendants (deeper ones named "Padre › Hijo"); a childless root is a
 * plain option. Archived nodes and their subtrees are left out.
 */
export function categoryOptions(tree: CategoryNodeDto[]): CategoryOption[] {
  const out: CategoryOption[] = [];
  for (const root of live(tree)) {
    const children = live(root.children);
    if (children.length === 0) {
      out.push({ id: root.id, name: root.name });
      continue;
    }
    out.push({ id: root.id, name: root.name, group: root.name, groupId: root.id });
    const walk = (nodes: CategoryNodeDto[], prefix: string) => {
      for (const n of live(nodes)) {
        const name = prefix ? `${prefix} › ${n.name}` : n.name;
        out.push({ id: n.id, name, group: root.name, groupId: root.id });
        walk(n.children, name);
      }
    };
    walk(children, "");
  }
  return out;
}

/** A category's name anywhere in a tree (archived nodes included), or `undefined`. */
export function categoryName(tree: CategoryNodeDto[], id: string): string | undefined {
  for (const n of tree) {
    if (n.id === id) return n.name;
    const below = categoryName(n.children, id);
    if (below !== undefined) return below;
  }
  return undefined;
}

/** The picker's list for a type: a purchase takes expense categories; transfers take none. */
export const listFor = (categories: CategoryOptions, type: string) =>
  type === "income"
    ? categories.income
    : type === "transfer" || type === "fx_exchange"
      ? []
      : categories.expense;

/**
 * Whether an edited transaction's stored category can stay: it is in its kind's list, or
 * that list is unavailable (so nothing can be checked and the edit must still save, F10).
 */
export function keepsCategory(categories: CategoryOptions, initial: TxDetailDto) {
  const list = listFor(categories, initial.kind);
  return list === undefined || list.some((c) => c.id === initial.categoryId);
}
