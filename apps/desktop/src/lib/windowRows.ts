import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { defaultRangeExtractor, useWindowVirtualizer, type Range, type VirtualItem } from "@tanstack/react-virtual";

/** Lists over 50 rows virtualize with the window (MASTER R3; recurring.md, cards.md "Scrolling"). */
const VIRTUALIZE_AFTER = 50;

const markedIndex = (row: Element) => Number(row.getAttribute("data-window-index"));

/**
 * The range to render, with the row of `list` that holds focus, or whose options are open, kept in it (marked `data-window-index`).
 * `indexOf` says where that row is now, for a list that loses rows: its mark is from the last render.
 */
export function withFocusedRow(range: Range, list: Element | null, indexOf = markedIndex) {
  const base = defaultRangeExtractor(range);
  const active = document.activeElement;
  // An open list of options has focus outside the row, and goes when the row does.
  const holder = active && list?.contains(active) ? active : list?.querySelector('[role="combobox"][aria-expanded="true"]');
  const row = holder?.closest("[data-window-index]");
  const p = row ? indexOf(row) : -1;
  return p < 0 || p >= range.count || base.includes(p) ? base : [...base, p].sort((x, y) => x - y);
}

/** Rendered rows with the space each leaves before it, and the space after the last. */
export function placedRows(rows: VirtualItem[], totalSize: number, scrollMargin: number) {
  let end = scrollMargin;
  const items = rows.map((v) => {
    const item = { index: v.index, padBefore: v.start - end };
    end = v.end;
    return item;
  });
  return { items, padBottom: rows.length > 0 ? totalSize - (end - scrollMargin) : 0 };
}

/**
 * The rows of a fixed-height list that the window shows. Up to 50 rows: all of them. Past 50,
 * only those near the window, with spacer heights so the list keeps its length.
 * The list's offset from the page top is re-measured when the layout moves (a banner).
 * `scrollToIndex` brings a row into the window, so focus can reach one that isn't rendered; it
 * says whether it scrolled (only a virtualized list does).
 * A row marked `data-window-index={i}` that holds focus stays rendered while the window scrolls
 * away from it (cards.md "Scrolling"); `items` then has a gap before the rows after it.
 * With `rowId`, `rowHeight` is only the first guess: each row passes `measureRow` as its `ref` and
 * carries `data-window-index`, and the row with that id takes the height it has, wherever it moves.
 * `rowId` keeps its identity while the rows stay the same.
 */
export function useWindowRows<T extends HTMLElement>(count: number, rowHeight: number, rowId?: (index: number) => string) {
  const virtual = count > VIRTUALIZE_AFTER;
  const ref = useRef<T>(null);
  const [scrollMargin, setScrollMargin] = useState(0);
  useLayoutEffect(() => {
    if (!virtual) return;
    const measure = () => setScrollMargin((ref.current?.getBoundingClientRect().top ?? 0) + window.scrollY);
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(document.body);
    return () => observer?.disconnect();
  }, [virtual]);
  const rangeExtractor = useCallback((range: Range) => withFocusedRow(range, ref.current), []);
  const virtualizer = useWindowVirtualizer({
    count,
    estimateSize: () => rowHeight,
    overscan: 10,
    scrollMargin,
    rangeExtractor,
    enabled: virtual,
    ...(rowId && {
      getItemKey: rowId,
      indexAttribute: "data-window-index",
      // No layout yet: the guess, never a height of 0, which would render every row.
      measureElement: (el: Element) => (el as HTMLElement).offsetHeight || rowHeight,
    }),
  });
  const measureRow = virtual && rowId ? virtualizer.measureElement : undefined;
  const scrollToIndex = useCallback(
    (index: number) => {
      if (!virtual || count === 0) return false;
      virtualizer.scrollToIndex(Math.min(Math.max(index, 0), count - 1));
      return true;
    },
    [virtual, count, virtualizer],
  );
  const rows = virtualizer.getVirtualItems();
  // On the render that starts virtualizing, the window isn't measured yet: a focused row stays.
  const isStarting = virtual && rows.length === 0 && !!ref.current?.contains(document.activeElement);
  if (!virtual || isStarting) {
    const indices = Array.from({ length: count }, (_, i) => i);
    return { ref, scrollToIndex, measureRow, indices, items: indices.map((index) => ({ index, padBefore: 0 })), padTop: 0, padBottom: 0 };
  }
  const { items, padBottom } = placedRows(rows, virtualizer.getTotalSize(), scrollMargin);
  return {
    ref,
    scrollToIndex,
    measureRow,
    indices: items.map((i) => i.index),
    items,
    padTop: items[0]?.padBefore ?? 0,
    padBottom,
  };
}
