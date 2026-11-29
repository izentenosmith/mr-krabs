import {
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Archive, ChevronDown, ChevronRight } from "lucide-react";
import type { ReportCategoryDto } from "@mr-krabs/api-client";

import { useTreegridKeyboard, type TreegridFocus, type TreegridRowModel } from "@/components/treegrid/useTreegridKeyboard";
import { cn } from "@/lib/utils";

import {
  reportGridRows,
  type ReportGridInputRow,
  type ReportGridRow,
  type ReportGridSummaryRow,
} from "./reportGridRows";

/** A category or summary row as a column's `cell` sees it. */
export type ReportGridDataRow<R> =
  | { type: "category"; key: string; category: ReportCategoryDto; data: R }
  | { type: "summary"; key: string; label: string; data: R };

export interface ReportGridCellContext {
  focused: boolean;
  rowKey: string;
  columnId: string;
}

export interface ReportGridColumn<R> {
  id: string;
  header: ReactNode;
  /** The header cell's accessible name, when `header` alone doesn't say it (a day number). */
  headerLabel?: string;
  /** The current period's column (today, the current month): `aria-current="date"`, `bg-accent`. */
  current?: boolean;
  /** The header cell takes focus (a button inside it, e.g. calendar quick-add). */
  headerFocusable?: boolean;
  /** Column min width in px; the column grows to fit its widest content. */
  minWidth: number;
  align?: "start" | "end";
  /** "end": sticky on the right (calendar Total). */
  sticky?: "end";
  /** The cell's content; `null` is an empty cell, which never takes focus. */
  cell: (row: ReportGridDataRow<R>, ctx: ReportGridCellContext) => ReactNode | null;
}

/** Imperative focus for in-cell edit flows (budget.md: Enter to the next row, Tab, Esc). */
export interface ReportGridHandle {
  /** Focus a cell, rendering its row first if it is outside the virtualized window. */
  focusCell(rowKey: string, columnId: string): void;
  /** Keys of the visible body rows in order (collapsed subtrees left out; no header). */
  visibleRowKeys(): string[];
}

export interface ReportGridProps<R> {
  handleRef?: Ref<ReportGridHandle>;
  /** The treegrid's accessible name. */
  label: string;
  /** First (row header) column's header, e.g. "Categoría". */
  firstColumnHeader: string;
  /** Min width of the first column in px (budget.md: 240; calendar.md: 200). */
  firstColumnWidth?: number;
  columns: ReportGridColumn<R>[];
  rows: ReportGridInputRow<R>[];
  summaryRows?: ReportGridSummaryRow<R>[];
  /** Extension point: page keys on a cell, handled first; true when handled. */
  onCellKey?: (e: KeyboardEvent, at: { rowKey: string; columnId: string }) => boolean;
  /** Enter on a cell; true when handled (default: follow its link or press its button). */
  onCellActivate?: (at: { rowKey: string; columnId: string }) => boolean;
  /** An in-cell edit is open: the grid handles no keys and doesn't move focus. */
  editing?: boolean;
  busy?: boolean;
  className?: string;
}

const ROW = 36; // MASTER §4
const VIRTUALIZE_ABOVE = 50; // MASTER §7: lists over 50 rows are virtualized
const HEADER_KEY = "header";
// A stable default, so the row memos don't recompute on every render.
const NO_SUMMARY: never[] = [];

/** What a column's `cell` sees of a row; a section row has no cells. */
function dataRow<R>(r: ReportGridRow<R>): ReportGridDataRow<R> | null {
  if (r.type === "category") return { type: "category", key: r.key, category: r.category, data: r.data };
  if (r.type === "summary") return { type: "summary", key: r.key, label: r.label, data: r.data };
  return null;
}

const indent = (level: number): CSSProperties => ({ paddingInlineStart: 12 + 16 * (level - 1) });

/**
 * The report treegrid (budget.md "Report grid (shared)"): section rows per kind, levels,
 * expand/collapse, group and archived styling, sticky header, first column (and an optional
 * sticky last column and bottom rows), and the shared keyboard. Pages own the cell content.
 */
export function ReportGrid<R>({
  label,
  firstColumnHeader,
  firstColumnWidth = 240,
  columns,
  rows,
  summaryRows = NO_SUMMARY,
  onCellKey,
  onCellActivate,
  editing = false,
  busy = false,
  className,
  handleRef,
}: ReportGridProps<R>) {
  const { t } = useTranslation();
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const setExpanded = (key: string, expanded: boolean) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (expanded) next.delete(key);
      else next.add(key);
      return next;
    });
  const { all, body, bottom } = useMemo(() => {
    const visible = reportGridRows(rows, summaryRows, collapsed);
    const sticky = (r: ReportGridRow<R>) => r.type === "summary" && r.stickyBottom;
    return { all: visible, body: visible.filter((r) => !sticky(r)), bottom: visible.filter(sticky) };
  }, [rows, summaryRows, collapsed]);
  const hasHeaderStop = columns.some((c) => c.headerFocusable);
  const endColumn = columns.find((c) => c.sticky === "end");

  const contentOf = (r: ReportGridRow<R>, i: number, focused: boolean): ReactNode | null => {
    const d = dataRow(r);
    const column = columns[i];
    return d && column ? column.cell(d, { focused, rowKey: r.key, columnId: column.id }) : null;
  };

  // Keyboard model: the header row (if a header cell takes focus), body rows, bottom rows.
  // Pages pass memoized `columns`, so the model changes only with rows and columns.
  const model = useMemo(() => {
    const cellsOf = (r: ReportGridRow<R>) => {
      const d = dataRow(r);
      return [true, ...columns.map((c) => !!d && c.cell(d, { focused: false, rowKey: r.key, columnId: c.id }) !== null)];
    };
    const m: TreegridRowModel[] = [];
    if (hasHeaderStop) {
      m.push({ key: HEADER_KEY, header: true, cells: [false, ...columns.map((c) => !!c.headerFocusable)] });
    }
    for (const r of [...body, ...bottom]) {
      m.push({
        key: r.key,
        level: r.level,
        parentKey: r.type === "category" ? r.parentKey : undefined,
        expanded: r.type === "summary" ? undefined : r.expanded,
        cells: cellsOf(r),
      });
    }
    return m;
  }, [body, bottom, columns, hasHeaderStop]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const virtual = body.length > VIRTUALIZE_ABOVE;
  const virtualizer = useVirtualizer({
    count: body.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW,
    overscan: 10,
    enabled: virtual,
    scrollPaddingStart: ROW,
    scrollPaddingEnd: ROW * bottom.length,
  });

  const kb = useTreegridKeyboard({
    rows: model,
    suspended: editing,
    onToggle: (key, expanded) => setExpanded(key, expanded),
    onKey: (e, at) => (at.col && at.col > 0 && onCellKey ? onCellKey(e, cellAt(at)) : false),
    onActivate: (at) => (at.col && at.col > 0 && onCellActivate ? onCellActivate(cellAt(at)) : false),
    scrollToRow: (index) => {
      const bodyIndex = index - (hasHeaderStop ? 1 : 0);
      if (virtual && bodyIndex >= 0 && bodyIndex < body.length) virtualizer.scrollToIndex(bodyIndex);
    },
  });
  useImperativeHandle(
    handleRef,
    () => ({
      focusCell: (rowKey, columnId) => {
        const index = columns.findIndex((c) => c.id === columnId);
        if (index < 0 || !model.some((r) => r.key === rowKey)) return;
        kb.setFocus({ rowKey, col: index + 1 }, { dom: true });
      },
      visibleRowKeys: () => model.filter((r) => !r.header).map((r) => r.key),
    }),
    [columns, model, kb],
  );
  const cellAt = (at: TreegridFocus) => ({ rowKey: at.rowKey, columnId: columns[(at.col ?? 1) - 1]?.id ?? "" });
  const isFocused = (rowKey: string, col: number) => kb.focus?.rowKey === rowKey && kb.focus.col === col;

  /** Click on a row header: flip an expandable row. */
  const toggle = (key: string, expanded: boolean | undefined) => {
    if (expanded !== undefined) setExpanded(key, !expanded);
  };

  const rowCount = 1 + all.length;
  const indexOf = (r: ReportGridRow<R>) => 2 + all.indexOf(r);
  const ring = "outline-none focus-visible:ring-[3px] focus-visible:ring-inset focus-visible:ring-ring/50";
  const surface = (r: ReportGridRow<R>) =>
    r.type === "category" && r.category.isGroup ? "bg-muted font-medium" : "bg-card";
  const minWidth = (c: ReportGridColumn<R>): CSSProperties => ({ minWidth: c.minWidth });

  const renderRow = (r: ReportGridRow<R>) => {
    const archived = r.type === "category" && r.category.isArchived;
    const rowProps = kb.rowProps(r.key);
    const name =
      r.type === "section"
        ? t(r.kind === "income" ? "report.sectionIncome" : "report.sectionExpense")
        : r.type === "category"
          ? r.category.name
          : r.label;
    const expanded = r.type === "summary" ? undefined : r.expanded;
    return (
      <tr
        key={r.key}
        {...rowProps}
        role="row"
        aria-level={r.level}
        aria-setsize={r.setSize}
        aria-posinset={r.posInSet}
        aria-expanded={expanded}
        aria-rowindex={indexOf(r)}
        className={cn("h-9", surface(r), ring)}
      >
        <th
          role="rowheader"
          scope="row"
          {...kb.cellProps(r.key, 0)}
          onClick={() => toggle(r.key, expanded)}
          className={cn(
            "sticky left-0 z-10 truncate border-r border-b text-left font-normal",
            surface(r),
            r.type === "section" && "text-muted-foreground text-xs font-medium",
            r.type === "summary" && "font-medium",
            expanded !== undefined && "cursor-pointer",
            ring,
          )}
          style={{ ...indent(r.level), minWidth: firstColumnWidth, maxWidth: firstColumnWidth }}
          title={name}
        >
          <span className="flex items-center gap-1">
            {expanded !== undefined &&
              (expanded ? (
                <ChevronDown aria-hidden className="size-4 shrink-0" />
              ) : (
                <ChevronRight aria-hidden className="size-4 shrink-0" />
              ))}
            <span className={cn("truncate", archived && "text-muted-foreground")}>{name}</span>
            {archived && (
              <>
                <Archive aria-hidden className="text-muted-foreground size-3.5 shrink-0" />
                <span className="sr-only">{t("report.archived")}</span>
              </>
            )}
          </span>
        </th>
        {columns.map((c, i) => {
          const focused = isFocused(r.key, i + 1);
          const content = contentOf(r, i, focused);
          const props = content === null ? { tabIndex: undefined } : kb.cellProps(r.key, i + 1);
          return (
            <td
              key={c.id}
              role="gridcell"
              {...props}
              className={cn(
                "border-b px-3 whitespace-nowrap",
                c.align === "end" && "text-right",
                c.sticky === "end" && cn("sticky right-0 z-10 border-l", surface(r)),
                ring,
              )}
              style={minWidth(c)}
            >
              {content}
            </td>
          );
        })}
      </tr>
    );
  };

  const items = virtual ? virtualizer.getVirtualItems() : [];
  const padTop = virtual ? (items[0]?.start ?? 0) : 0;
  const padBottom = virtual ? virtualizer.getTotalSize() - (items.at(-1)?.end ?? 0) : 0;
  const spacer = (h: number, key: string) =>
    h > 0 ? (
      <tr key={key} aria-hidden style={{ height: h }}>
        <td colSpan={columns.length + 1} />
      </tr>
    ) : null;

  return (
    <div
      ref={scrollRef}
      data-treegrid-scroll
      aria-busy={busy || undefined}
      className={cn("bg-card relative overflow-auto rounded-lg border", className)}
      style={{
        scrollPaddingTop: ROW,
        scrollPaddingBottom: ROW * bottom.length,
        scrollPaddingLeft: firstColumnWidth,
        scrollPaddingRight: endColumn?.minWidth ?? 0,
      }}
    >
      <table
        role="treegrid"
        aria-label={label}
        aria-rowcount={rowCount}
        {...kb.gridProps}
        className="w-max min-w-full border-separate border-spacing-0 text-[13px] tabular-nums"
      >
        <thead>
          <tr role="row" aria-rowindex={1} className="h-9">
            <th
              role="columnheader"
              scope="col"
              className="bg-card text-muted-foreground sticky top-0 left-0 z-[11] border-r border-b px-3 text-left text-xs font-medium"
              style={{ minWidth: firstColumnWidth }}
            >
              {firstColumnHeader}
            </th>
            {columns.map((c, i) => (
              <th
                key={c.id}
                role="columnheader"
                scope="col"
                {...(c.headerFocusable ? kb.cellProps(HEADER_KEY, i + 1) : {})}
                aria-label={c.headerLabel}
                aria-current={c.current ? "date" : undefined}
                className={cn(
                  "text-muted-foreground sticky top-0 z-10 border-b px-3 text-xs font-medium whitespace-nowrap",
                  c.current ? "bg-accent" : "bg-card",
                  c.align === "end" ? "text-right" : "text-left",
                  c.sticky === "end" && "right-0 z-[11] border-l",
                  ring,
                )}
                style={minWidth(c)}
              >
                {c.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {virtual ? (
            <>
              {spacer(padTop, "pad-top")}
              {items.map((item) => {
                const r = body[item.index];
                // Rows are a fixed 36px (MASTER §4), so they are not measured.
                return r ? renderRow(r) : null;
              })}
              {spacer(padBottom, "pad-bottom")}
            </>
          ) : (
            body.map((r) => renderRow(r))
          )}
        </tbody>
        {bottom.length > 0 && (
          <tfoot className="[&_td]:sticky [&_td]:bottom-0 [&_th]:sticky [&_th]:bottom-0 [&_th]:z-[11]">
            {bottom.map((r) => renderRow(r))}
          </tfoot>
        )}
      </table>
    </div>
  );
}
