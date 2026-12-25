import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { defaultRangeExtractor, useWindowVirtualizer, type Range } from "@tanstack/react-virtual";

/** Lists over 50 rows virtualize with the window (MASTER R3; recurring.md, cards.md "Scrolling"). */
const VIRTUALIZE_AFTER = 50;

/**
 * The rows of a fixed-height list that the window shows. Up to 50 rows: all of them. Past 50,
 * only those near the window, with spacer heights so the list keeps its length.
 * The list's offset from the page top is re-measured when the layout moves (a banner).
 * `scrollToIndex` brings a row into the window, so focus can reach one that isn't rendered; it
 * says whether it scrolled (only a virtualized list does).
 * A row marked `data-window-index={i}` that holds focus stays rendered while the window scrolls
 * away from it (cards.md "Scrolling"); `items` then has a gap before the rows after it.
 * With `measured`, `rowHeight` is only the first guess: each row passes `measureRow` as its `ref` and
 * carries `data-window-index`, and takes the height it has.
 */
export function useWindowRows<T extends HTMLElement>(count: number, rowHeight: number, { measured = false } = {}) {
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
  // The focused row, read when the range is computed, is kept in it.
  const rangeExtractor = useCallback((range: Range) => {
    const base = defaultRangeExtractor(range);
    const active = document.activeElement;
    const row = active && ref.current?.contains(active) ? active.closest("[data-window-index]") : null;
    const p = row ? Number(row.getAttribute("data-window-index")) : -1;
    return p < 0 || p >= range.count || base.includes(p) ? base : [...base, p].sort((x, y) => x - y);
  }, []);
  const virtualizer = useWindowVirtualizer({
    count,
    estimateSize: () => rowHeight,
    overscan: 10,
    scrollMargin,
    rangeExtractor,
    enabled: virtual,
    ...(measured && {
      indexAttribute: "data-window-index",
      // No layout yet: the guess, never a height of 0, which would render every row.
      measureElement: (el: Element) => (el as HTMLElement).offsetHeight || rowHeight,
    }),
  });
  const measureRow = virtual && measured ? virtualizer.measureElement : undefined;
  const scrollToIndex = useCallback(
    (index: number) => {
      if (!virtual || count === 0) return false;
      virtualizer.scrollToIndex(Math.min(Math.max(index, 0), count - 1));
      return true;
    },
    [virtual, count, virtualizer],
  );
  if (!virtual) {
    const indices = Array.from({ length: count }, (_, i) => i);
    return { ref, scrollToIndex, measureRow, indices, items: indices.map((index) => ({ index, padBefore: 0 })), padTop: 0, padBottom: 0 };
  }
  const virtualItems = virtualizer.getVirtualItems();
  let end = scrollMargin;
  const items = virtualItems.map((v) => {
    const item = { index: v.index, padBefore: v.start - end };
    end = v.end;
    return item;
  });
  const last = virtualItems.at(-1);
  return {
    ref,
    scrollToIndex,
    measureRow,
    indices: items.map((i) => i.index),
    items,
    padTop: items[0]?.padBefore ?? 0,
    padBottom: last ? virtualizer.getTotalSize() - (last.end - scrollMargin) : 0,
  };
}
