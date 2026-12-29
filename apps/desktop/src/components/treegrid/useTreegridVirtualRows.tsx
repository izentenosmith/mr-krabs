import { useRef, type CSSProperties, type ReactNode } from "react";
import { defaultRangeExtractor, observeElementRect, useVirtualizer } from "@tanstack/react-virtual";

/** Table rows have a fixed height, 36px unless the page says otherwise (MASTER §4), so rendered rows are never measured. */
export const TREEGRID_ROW_HEIGHT = 36;
/** MASTER §7: lists over 50 rows are virtualized. */
export const VIRTUALIZE_ABOVE = 50;

export interface UseTreegridVirtualRowsOptions<T> {
  /** Body rows in order: the rows that scroll (sticky header and footer rows excluded). */
  rows: T[];
  rowKey: (row: T) => string;
  /** Rows above the body (the header row): offsets `aria-rowindex`. Default 1. */
  headerRows?: number;
  /** Sticky rows below the body: scroll padding and `aria-rowcount`. Default 0. */
  footerRows?: number;
  /** Height of a body row; header and footer rows are always 36px. Default 36. */
  rowHeight?: number;
  /** The region's own CSS min-height, for a first window before it is laid out. Default 0. */
  minHeight?: number;
}

/**
 * Row virtualization for a treegrid `<table>` (X-27): above 50 body rows only a window is
 * rendered, with spacer rows for the gaps. The roving tab stop's row (set with `pin`) stays
 * rendered wherever the window is, so the grid always has its one tab stop and a focused row
 * is never unmounted by scrolling. Both modes render one keyed list, and the first virtual
 * render already has a window, so crossing 50 rows remounts nothing. `aria-rowindex` follows
 * presentation order: header rows, body rows, footer rows.
 */
export function useTreegridVirtualRows<T>({
  rows,
  rowKey,
  headerRows = 1,
  footerRows = 0,
  rowHeight = TREEGRID_ROW_HEIGHT,
  minHeight = 0,
}: UseTreegridVirtualRowsOptions<T>) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const pinned = useRef(-1);
  const virtual = rows.length > VIRTUALIZE_ABOVE;
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: 10,
    enabled: virtual,
    // The region's current size, so the first virtual render already has a window.
    initialRect: { width: 0, height: Math.max(scrollRef.current?.clientHeight ?? 0, minHeight) },
    observeElementRect: (instance, tell) => observeElementRect(instance, (rect) => tell({ ...rect, height: Math.max(rect.height, minHeight) })),
    // …at the region's current scroll position, so rows in view stay mounted (F52).
    initialOffset: () => scrollRef.current?.scrollTop ?? 0,
    scrollPaddingStart: TREEGRID_ROW_HEIGHT * headerRows,
    scrollPaddingEnd: TREEGRID_ROW_HEIGHT * footerRows,
    rangeExtractor: (range) => {
      const indexes = defaultRangeExtractor(range);
      const pin = pinned.current;
      if (pin < 0 || pin >= rows.length || indexes.includes(pin)) return indexes;
      return [...indexes, pin].sort((a, b) => a - b);
    },
  });

  return {
    /** The scroll container (`overflow-auto`, `data-treegrid-scroll`). */
    scrollRef,
    virtual,
    /** CSS scroll padding for the sticky header and footer rows (WCAG 2.4.11). */
    scrollPadding: {
      scrollPaddingTop: TREEGRID_ROW_HEIGHT * headerRows,
      scrollPaddingBottom: TREEGRID_ROW_HEIGHT * footerRows,
    } satisfies CSSProperties,
    /** Keep this row rendered (the roving tab stop's row); call on every render. */
    pin: (key: string | null | undefined) => {
      pinned.current = key == null ? -1 : rows.findIndex((r) => rowKey(r) === key);
    },
    /** Bring body row `index` into the rendered window. */
    scrollToRow: (index: number) => {
      if (virtual && index >= 0 && index < rows.length) virtualizer.scrollToIndex(index);
    },
    /** Index of the last body row rendered, `-1` with none: what a paged table has to load. Call it after `pin`. */
    lastShown: () => (virtual ? (virtualizer.getVirtualItems().at(-1)?.index ?? -1) : rows.length - 1),
    ariaRowCount: headerRows + rows.length + footerRows,
    /** `aria-rowindex` of footer row `j` (0-based). */
    footerRowIndex: (j: number) => headerRows + rows.length + j + 1,
    /**
     * The body as one keyed list: every row, or the rendered window with spacer rows
     * (`colSpan` cells wide) for the gaps. `render` gets the row's `aria-rowindex`.
     */
    renderRows: (render: (row: T, ariaRowIndex: number) => ReactNode, colSpan: number): ReactNode[] => {
      if (!virtual) return rows.map((r, i) => render(r, headerRows + i + 1));
      const spacer = (height: number, key: string) => (
        <tr key={key} aria-hidden style={{ height }}>
          <td colSpan={colSpan} />
        </tr>
      );
      const out: ReactNode[] = [];
      const items = virtualizer.getVirtualItems();
      // A region that measures 0 high (a hidden panel, before layout) gets no window from the
      // virtualizer: the pinned stop row still renders, so the grid keeps its tab stop (F46).
      const pin = pinned.current;
      const pinRow = pin >= 0 ? rows[pin] : undefined;
      if (items.length === 0 && pinRow !== undefined) {
        const top = pin * rowHeight;
        if (top > 0) out.push(spacer(top, "gap-pin"));
        out.push(render(pinRow, headerRows + pin + 1));
        const rest = virtualizer.getTotalSize() - top - rowHeight;
        if (rest > 0) out.push(spacer(rest, "gap-end"));
        return out;
      }
      let end = 0;
      for (const item of items) {
        const r = rows[item.index];
        if (r === undefined) continue;
        if (item.start > end) out.push(spacer(item.start - end, `gap-${item.index}`));
        out.push(render(r, headerRows + item.index + 1));
        end = item.end;
      }
      const total = virtualizer.getTotalSize();
      if (total > end) out.push(spacer(total - end, "gap-end"));
      return out;
    },
  };
}
