import type { CategoryKind, CategoryNodeDto } from "@mr-krabs/api-client";

export type Kind = CategoryKind;

/**
 * Layout of `category_tree`'s answer for the Categories page (pages/categories.md). The tree
 * stays in Rust's nesting and order (X-16: orphan and cycle rows come back as roots); this
 * module only decides what is shown and which positions `category_move` is sent. No money.
 */

/** One shown row of the treegrid. */
export interface TreeRow {
  node: CategoryNodeDto;
  /** `aria-level`: nesting depth + 1. */
  level: number;
  /** `aria-posinset` / `aria-setsize`, over visible siblings. */
  posinset: number;
  setsize: number;
  /** The structural parent (`null` at a root), which may differ from `node.parentId` (X-16). */
  parent: CategoryNodeDto | null;
  hasChildren: boolean;
  expanded: boolean;
  /** Archived in effect: its own flag or an ancestor's (DEC-30 Q10, X-19). */
  archived: boolean;
  /**
   * Set when the row is archived and its parent is too: the topmost archived ancestor, which
   * "Desarchivar «…»" unarchives (Q-ui-categories-2). The DTO's flag is the one in effect, so
   * a row whose parent is live is the one archived by itself.
   */
  archivedThrough?: CategoryNodeDto;
}

export interface LayoutOptions {
  showArchived: boolean;
  /** Ids of collapsed parents; parents start expanded (per window, not persisted). */
  collapsed: ReadonlySet<string>;
}

const rootsOf = (tree: CategoryNodeDto[], kind: Kind) => tree.filter((n) => n.kind === kind);

/** Whether a row is shown: live, or archived while archived rows are shown. */
const shown = (archived: boolean, showArchived: boolean) => showArchived || !archived;

export function visibleRows(tree: CategoryNodeDto[], kind: Kind, opts: LayoutOptions): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (
    nodes: CategoryNodeDto[],
    level: number,
    parent: CategoryNodeDto | null,
    parentArchived: boolean,
    archiveTop: CategoryNodeDto | undefined,
  ) => {
    const visible = nodes.filter((n) => shown(parentArchived || n.isArchived, opts.showArchived));
    visible.forEach((node, i) => {
      const archived = parentArchived || node.isArchived;
      const archivedThrough = archived && parentArchived ? archiveTop : undefined;
      const children = node.children.filter((c) => shown(archived || c.isArchived, opts.showArchived));
      const expanded = !opts.collapsed.has(node.id);
      rows.push({
        node,
        level,
        posinset: i + 1,
        setsize: visible.length,
        parent,
        hasChildren: children.length > 0,
        expanded,
        archived,
        archivedThrough,
      });
      if (expanded) walk(node.children, level + 1, node, archived, archivedThrough ?? (archived ? node : undefined));
    });
  };
  walk(rootsOf(tree, kind), 1, null, false, undefined);
  return rows;
}

interface Located {
  node: CategoryNodeDto;
  parent: CategoryNodeDto | null;
  /** Archived in effect. */
  archived: boolean;
}

/** Finds a node of `kind` with its structural parent. */
function locate(tree: CategoryNodeDto[], kind: Kind, id: string): Located | undefined {
  const search = (nodes: CategoryNodeDto[], parent: CategoryNodeDto | null, archived: boolean): Located | undefined => {
    for (const node of nodes) {
      const a = archived || node.isArchived;
      if (node.id === id) return { node, parent, archived: a };
      const found = search(node.children, node, a);
      if (found) return found;
    }
    return undefined;
  };
  return search(rootsOf(tree, kind), null, false);
}

/** `id` and its structural ancestors, nearest first (expanding them shows the row). */
export function ancestorsOf(tree: CategoryNodeDto[], kind: Kind, id: string): string[] {
  const out: string[] = [];
  let at = locate(tree, kind, id);
  while (at) {
    out.push(at.node.id);
    at = at.parent ? locate(tree, kind, at.parent.id) : undefined;
  }
  return out;
}

/** Unfiltered siblings of `id`, itself included: its parent's children, or the kind's roots (X-20). */
export function siblingsOf(tree: CategoryNodeDto[], kind: Kind, id: string): CategoryNodeDto[] {
  const at = locate(tree, kind, id);
  if (!at) return [];
  return at.parent ? at.parent.children : rootsOf(tree, kind);
}

/** The children `category_move` places among: under `parentId`, or the kind's roots. */
function childrenOf(tree: CategoryNodeDto[], kind: Kind, parentId: string | null) {
  if (parentId === null) return { list: rootsOf(tree, kind), archived: false };
  const at = locate(tree, kind, parentId);
  return { list: at?.node.children ?? [], archived: at?.archived ?? false };
}

export interface MoveTarget {
  parentId: string | null;
  /** Position in the resulting unfiltered sibling list (`category_move.index`). */
  index: number;
  /** Position among visible siblings after the move, for the announcement. */
  position: number;
  of: number;
}

/**
 * ⌥↑ / ⌥↓: the row passes the previous / next visible sibling. `null` when there is none.
 */
export function moveTarget(
  tree: CategoryNodeDto[],
  kind: Kind,
  id: string,
  direction: "up" | "down",
  showArchived: boolean,
): MoveTarget | null {
  const at = locate(tree, kind, id);
  if (!at) return null;
  const parentArchived = at.parent ? (locate(tree, kind, at.parent.id)?.archived ?? false) : false;
  const isShown = (n: CategoryNodeDto) => shown(parentArchived || n.isArchived, showArchived);
  const siblings = at.parent ? at.parent.children : rootsOf(tree, kind);
  const others = siblings.filter((s) => s.id !== id);
  const self = siblings.findIndex((s) => s.id === id);
  const step = direction === "down" ? 1 : -1;
  let j = self + step;
  while (j >= 0 && j < siblings.length && !isShown(siblings[j]!)) j += step;
  const passed = siblings[j];
  if (!passed) return null;
  const at2 = others.findIndex((s) => s.id === passed.id);
  const index = direction === "down" ? at2 + 1 : at2;
  const order = [...others];
  order.splice(index, 0, at.node);
  const visible = order.filter(isShown);
  return {
    parentId: at.parent?.id ?? null,
    index,
    position: visible.findIndex((s) => s.id === id) + 1,
    of: visible.length,
  };
}

/** A category to choose in a searchable select: its id and its "Padre › Hijo" path. */
export interface ParentOption {
  value: string;
  label: string;
}

/**
 * A picker's value as it is shown: a choice that left `options` (archived or deleted while a
 * dialog is open) reads as the empty choice, and the form sends what it shows (DEC-57).
 */
export function shownChoice(options: readonly ParentOption[], value: string): string {
  return options.some((o) => o.value === value) ? value : "";
}

/**
 * The kind's live categories, depth first, named by path. `exclude` and its descendants are
 * left out (a category can't go into itself or its subtree, DEC-30 Q10).
 */
export function parentOptions(tree: CategoryNodeDto[], kind: Kind, exclude?: string): ParentOption[] {
  const out: ParentOption[] = [];
  const walk = (nodes: CategoryNodeDto[], prefix: string) => {
    for (const n of nodes) {
      if (n.isArchived || n.id === exclude) continue;
      const label = prefix ? `${prefix} › ${n.name}` : n.name;
      out.push({ value: n.id, label });
      walk(n.children, label);
    }
  };
  walk(rootsOf(tree, kind), "");
  return out;
}

export type PositionOption =
  | { kind: "start"; index: 0 }
  | { kind: "after"; id: string; name: string; index: number }
  | { kind: "end"; index: number };

/**
 * "Posición" choices for moving `movingId` under `parentId` (`null`: the kind's roots): the
 * start, after each other visible sibling, and the end, each with its unfiltered `index`.
 */
export function positionOptions(
  tree: CategoryNodeDto[],
  kind: Kind,
  parentId: string | null,
  movingId: string,
  showArchived: boolean,
): PositionOption[] {
  const { list, archived } = childrenOf(tree, kind, parentId);
  const others = list.filter((s) => s.id !== movingId);
  const after: PositionOption[] = [];
  others.forEach((s, i) => {
    if (shown(archived || s.isArchived, showArchived)) after.push({ kind: "after", id: s.id, name: s.name, index: i + 1 });
  });
  return [{ kind: "start", index: 0 }, ...after, { kind: "end", index: others.length }];
}
