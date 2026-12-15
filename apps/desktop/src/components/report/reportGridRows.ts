import type { CategoryKind, ReportCategoryDto } from "@mr-krabs/api-client";

/** A row the report grid renders, in order (budget.md "Report grid (shared)", Structure). */
export type ReportGridRow<R> =
  | {
      type: "section";
      key: string;
      kind: CategoryKind;
      level: 1;
      setSize: number;
      posInSet: number;
      expanded: boolean;
    }
  | {
      type: "category";
      key: string;
      category: ReportCategoryDto;
      data: R;
      level: number;
      parentKey: string;
      setSize: number;
      posInSet: number;
      /** Groups (`isGroup`) only. */
      expanded?: boolean;
    }
  | {
      type: "summary";
      key: string;
      label: string;
      data: R;
      level: 1;
      setSize: number;
      posInSet: number;
      stickyBottom: boolean;
    };

export interface ReportGridInputRow<R> {
  category: ReportCategoryDto;
  data: R;
}

export interface ReportGridSummaryRow<R> {
  key: string;
  label: string;
  data: R;
  stickyBottom?: boolean;
}

/**
 * The visible rows: a section row before each run of one `category.kind` (the DTO's order is
 * kept), category rows at `aria-level` = depth + 2 under their parent row, then the summary
 * rows at level 1. Rows under a collapsed section or group are left out; set size and position
 * count visible siblings (rows under the same parent row). No money is read.
 */
export function reportGridRows<R>(
  input: ReportGridInputRow<R>[],
  summary: ReportGridSummaryRow<R>[],
  collapsed: ReadonlySet<string>,
): ReportGridRow<R>[] {
  const out: ReportGridRow<R>[] = [];
  const sections: Extract<ReportGridRow<R>, { type: "section" }>[] = [];
  let run: { kind: CategoryKind; key: string; ids: Set<string> } | null = null;
  // Per run, a category's row key → whether it is visible (all of its ancestors expanded).
  const visible = new Map<string, boolean>();
  const seenKinds = new Map<CategoryKind, number>();

  for (const { category, data } of input) {
    if (!run || run.kind !== category.kind) {
      const n = seenKinds.get(category.kind) ?? 0;
      seenKinds.set(category.kind, n + 1);
      const key = n === 0 ? `section:${category.kind}` : `section:${category.kind}:${n}`;
      run = { kind: category.kind, key, ids: new Set() };
      const section = {
        type: "section" as const,
        key,
        kind: category.kind,
        level: 1 as const,
        setSize: 0,
        posInSet: 0,
        expanded: !collapsed.has(key),
      };
      sections.push(section);
      out.push(section);
    }
    // A parent outside this run (orphan, X-16) makes the row a root of the run.
    const parentKey =
      category.parentId && run.ids.has(category.parentId) ? category.parentId : run.key;
    run.ids.add(category.id);
    const parentVisible =
      parentKey === run.key ? !collapsed.has(run.key) : (visible.get(parentKey) ?? false) && !collapsed.has(parentKey);
    visible.set(category.id, parentVisible);
    if (!parentVisible) continue;
    out.push({
      type: "category",
      key: category.id,
      category,
      data,
      level: category.depth + 2,
      parentKey,
      setSize: 0,
      posInSet: 0,
      ...(category.isGroup ? { expanded: !collapsed.has(category.id) } : {}),
    });
  }

  for (const s of summary) {
    out.push({
      type: "summary",
      key: `summary:${s.key}`,
      label: s.label,
      data: s.data,
      level: 1,
      setSize: 0,
      posInSet: 0,
      stickyBottom: s.stickyBottom ?? false,
    });
  }

  // Sibling counts over visible rows; level-1 rows (sections and summaries) are one set.
  const groups = new Map<string, ReportGridRow<R>[]>();
  for (const r of out) {
    const parent = r.type === "category" ? r.parentKey : "";
    const list = groups.get(parent) ?? [];
    list.push(r);
    groups.set(parent, list);
  }
  for (const list of groups.values()) {
    list.forEach((r, i) => {
      r.setSize = list.length;
      r.posInSet = i + 1;
    });
  }
  return out;
}
