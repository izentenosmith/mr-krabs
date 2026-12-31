import {
  Fragment,
  isValidElement,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslation } from "react-i18next";
import { Archive, ChevronDown, ChevronRight } from "lucide-react";
import type { ReportCategoryDto } from "@mr-krabs/api-client";

import { GridRegion } from "@/components/treegrid/GridRegion";
import { ROW_RING_STYLE, rowRing } from "@/components/treegrid/rowRing";
import { TREEGRID_ROW_HEIGHT, useTreegridVirtualRows } from "@/components/treegrid/useTreegridVirtualRows";
import { useTreegridKeyboard, type TreegridFocus, type TreegridRowModel } from "@/components/treegrid/useTreegridKeyboard";
import { cn } from "@/lib/utils";
import { CUT_CELL, CUT_ROW, CutText } from "@/components/CutText";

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
  /** The cell's content; `null`, `undefined`, `false` or `""` is an empty cell, which never takes focus. */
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
  /** As it is mounted, scrolls sideways so the `current` column is the last whole one (calendar.md). */
  startAtCurrent?: boolean;
  className?: string;
}

const HEADER_KEY = "header";
// A stable default, so the row memos don't recompute on every render.
const NO_SUMMARY: never[] = [];

/** Content that renders nothing: the cell is empty and never takes focus (F32, F51). */
const isEmpty = (content: ReactNode | null): boolean =>
  content === null ||
  content === undefined ||
  typeof content === "boolean" ||
  content === "" ||
  (Array.isArray(content) && content.every(isEmpty)) ||
  (isValidElement<{ children?: ReactNode }>(content) &&
    content.type === Fragment &&
    isEmpty(content.props.children ?? null));

/** What a column's `cell` sees of a row; a section row has no cells. */
function dataRow<R>(r: ReportGridRow<R>): ReportGridDataRow<R> | null {
  if (r.type === "category") return { type: "category", key: r.key, category: r.category, data: r.data };
  if (r.type === "summary") return { type: "summary", key: r.key, label: r.label, data: r.data };
  return null;
}

const indent = (level: number): CSSProperties => ({ paddingInlineStart: 12 + 16 * (level - 1) });

/**
 * Place it on a grid page (a route with `staticData: gridPage`, inside `GridPage`): its region
 * fills the page and scrolls inside itself. Elsewhere it has no bounded height (DEC-48).
 *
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
  startAtCurrent = false,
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
  const { body, bottom, firstSummary } = useMemo(() => {
    const visible = reportGridRows(rows, summaryRows, collapsed);
    const sticky = (r: ReportGridRow<R>) => r.type === "summary" && r.stickyBottom;
    const body = visible.filter((r) => !sticky(r));
    const bottom = visible.filter(sticky);
    return { body, bottom, firstSummary: [...body, ...bottom].find((r) => r.type === "summary")?.key };
  }, [rows, summaryRows, collapsed]);
  const hasHeaderStop = columns.some((c) => c.headerFocusable);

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
      return [true, ...columns.map((c) => !!d && !isEmpty(c.cell(d, { focused: false, rowKey: r.key, columnId: c.id })))];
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

  const rowsView = useTreegridVirtualRows({
    rows: body,
    rowKey: (r) => r.key,
    footerRows: bottom.length,
  });

  const kb = useTreegridKeyboard({
    rows: model,
    suspended: editing,
    onToggle: (key, expanded) => setExpanded(key, expanded),
    onKey: (e, at) => (at.col && at.col > 0 && onCellKey ? onCellKey(e, cellAt(at)) : false),
    onActivate: (at) => (at.col && at.col > 0 && onCellActivate ? onCellActivate(cellAt(at)) : false),
    // Model indexes count the header row when it takes focus; body indexes don't.
    scrollToRow: (index) => rowsView.scrollToRow(index - (hasHeaderStop ? 1 : 0)),
  });
  useImperativeHandle(
    handleRef,
    () => ({
      focusCell: (rowKey, columnId) => {
        const index = columns.findIndex((c) => c.id === columnId);
        // Only a cell that can take focus: an unknown row, column or empty cell is ignored (F4).
        if (index < 0 || !model.find((r) => r.key === rowKey)?.cells[index + 1]) return;
        kb.setFocus({ rowKey, col: index + 1 }, { dom: true });
      },
      visibleRowKeys: () => model.filter((r) => !r.header).map((r) => r.key),
    }),
    [columns, model, kb],
  );
  rowsView.pin(kb.stop?.rowKey);
  const cellAt = (at: TreegridFocus) => ({ rowKey: at.rowKey, columnId: columns[(at.col ?? 1) - 1]?.id ?? "" });
  const isFocused = (rowKey: string, col: number) => kb.focus?.rowKey === rowKey && kb.focus.col === col;

  /** Click on a row header: flip an expandable row. */
  const toggle = (key: string, expanded: boolean | undefined) => {
    if (expanded !== undefined) setExpanded(key, !expanded);
  };

  const ring = "outline-none focus-visible:ring-[3px] focus-visible:ring-inset focus-visible:ring-focus-ring";
  const surface = (r: ReportGridRow<R>) =>
    r.type === "category" && r.category.isGroup ? "bg-muted font-medium" : "bg-card";
  const minWidth = (c: ReportGridColumn<R>): CSSProperties => ({ minWidth: c.minWidth });

  /**
   * `stickyBottom`: a footer row's distance from the region's bottom edge. Sticky offsets act
   * on cells, so each footer row's cells stack above the rows below it instead of all sitting
   * at the bottom (found at 1024×700, X-28).
   */
  const renderRow = (r: ReportGridRow<R>, ariaRowIndex: number, stickyBottom?: number) => {
    const sticky: CSSProperties = stickyBottom === undefined ? {} : { bottom: stickyBottom };
    const archived = r.type === "category" && r.category.isArchived;
    const rowProps = kb.rowProps(r.key);
    const name =
      r.type === "section"
        ? t(r.kind === "income" ? "report.sectionIncome" : "report.sectionExpense")
        : r.type === "category"
          ? r.category.name
          : r.label;
    const expanded = r.type === "summary" ? undefined : r.expanded;
    const topLine = r.key === firstSummary && "border-t-2"; // budget.md "Summary rows"
    return (
      <tr
        key={r.key}
        {...rowProps}
        {...CUT_ROW}
        role="row"
        aria-level={r.level}
        aria-setsize={r.setSize}
        aria-posinset={r.posInSet}
        aria-expanded={expanded}
        aria-rowindex={ariaRowIndex}
        className={cn("group/row h-9 outline-none", surface(r))}
      >
        <th
          role="rowheader"
          scope="row"
          {...kb.cellProps(r.key, 0)}
          onClick={() => toggle(r.key, expanded)}
          className={cn(
            "sticky left-0 z-10 truncate border-r border-b text-left font-normal",
            surface(r),
            rowRing(columns.length === 0 ? "only" : "first"),
            r.type === "section" && "text-muted-foreground text-xs font-medium",
            r.type === "summary" && "font-medium",
            topLine,
            expanded !== undefined && "cursor-pointer",
            ring,
          )}
          style={{ ...indent(r.level), minWidth: firstColumnWidth, maxWidth: firstColumnWidth, ...sticky }}
        >
          <span className="flex items-center gap-1">
            {expanded !== undefined &&
              (expanded ? (
                <ChevronDown aria-hidden className="size-4 shrink-0" />
              ) : (
                <ChevronRight aria-hidden className="size-4 shrink-0" />
              ))}
            <CutText className={cn(archived && "text-muted-foreground")}>{name}</CutText>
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
          const props = isEmpty(content) ? { tabIndex: undefined } : kb.cellProps(r.key, i + 1);
          return (
            <td
              key={c.id}
              role="gridcell"
              {...CUT_CELL}
              {...props}
              className={cn(
                // Every cell paints its row's surface: sticky cells (end column, bottom rows) must
                // hide what scrolls under them (F9).
                "border-b px-3 whitespace-nowrap",
                topLine,
                surface(r),
                rowRing(i === columns.length - 1 ? "last" : "middle"),
                c.align === "end" && "text-right",
                c.sticky === "end" && "sticky right-0 border-l",
                // Pinned cells sit above scrolling ones; a pinned footer row × the pinned end
                // column is a corner, above both (calendar.md).
                c.sticky === "end" || stickyBottom !== undefined ? "z-10" : undefined,
                c.sticky === "end" && stickyBottom !== undefined && "z-[11]",
                ring,
              )}
              style={{ ...minWidth(c), ...sticky }}
            >
              {content}
            </td>
          );
        })}
      </tr>
    );
  };

  // The pinned end column grows with its amounts (calendar.md): a focused cell is shown beside it at
  // the width it has, after every render that can change it.
  const { scrollRef } = rowsView;
  useLayoutEffect(() => {
    const region = scrollRef.current;
    const end = region?.querySelector("[data-end-column]")?.getBoundingClientRect().width ?? 0;
    if (region) region.style.scrollPaddingRight = `${Math.ceil(end)}px`;
  });
  // Once: a refetch or a new day keeps the position the user has.
  useLayoutEffect(() => {
    const region = scrollRef.current;
    const current = region?.querySelector('[aria-current="date"]')?.getBoundingClientRect();
    if (!startAtCurrent || !region || !current) return;
    const end = region.querySelector("[data-end-column]")?.getBoundingClientRect().width ?? 0;
    const hidden = current.right - (region.getBoundingClientRect().left + region.clientLeft + region.clientWidth - end);
    if (hidden > 0) region.scrollLeft = Math.ceil(hidden);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- as it is mounted

  // The grid's own scroll region (DEC-48): it fills the rest of a grid page and scrolls inside.
  return (
    <GridRegion
      ref={rowsView.scrollRef}
      aria-busy={busy || undefined}
      className={cn("bg-card relative rounded-lg border", className)}
      style={{
        ...rowsView.scrollPadding,
        scrollPaddingLeft: firstColumnWidth,
      }}
    >
      <table
        role="treegrid"
        aria-label={label}
        aria-rowcount={rowsView.ariaRowCount}
        style={ROW_RING_STYLE}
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
                data-end-column={c.sticky === "end" ? "" : undefined}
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
          {rowsView.renderRows(renderRow, columns.length + 1)}
        </tbody>
        {bottom.length > 0 && (
          <tfoot className="[&_td]:sticky [&_th]:sticky [&_th]:z-[11]">
            {bottom.map((r, j) =>
              renderRow(r, rowsView.footerRowIndex(j), TREEGRID_ROW_HEIGHT * (bottom.length - 1 - j)),
            )}
          </tfoot>
        )}
      </table>
    </GridRegion>
  );
}
