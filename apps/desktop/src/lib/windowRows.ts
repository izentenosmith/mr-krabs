import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { useWindowVirtualizer } from "@tanstack/react-virtual";

/** Lists over 50 rows virtualize with the window (MASTER R3; recurring.md, cards.md "Scrolling"). */
const VIRTUALIZE_AFTER = 50;

/**
 * The rows of a fixed-height list that the window shows. Up to 50 rows: all of them. Past 50,
 * only those near the window, with spacer heights above and below so the list keeps its length.
 * The list's offset from the page top is re-measured when the layout moves (a banner).
 * `scrollToIndex` brings a row into the window, so focus can reach one that isn't rendered; it
 * says whether it scrolled (only a virtualized list does).
 */
export function useWindowRows<T extends HTMLElement>(count: number, rowHeight: number) {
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
  const virtualizer = useWindowVirtualizer({
    count,
    estimateSize: () => rowHeight,
    overscan: 10,
    scrollMargin,
    enabled: virtual,
  });
  const scrollToIndex = useCallback(
    (index: number) => {
      if (!virtual || count === 0) return false;
      virtualizer.scrollToIndex(Math.min(Math.max(index, 0), count - 1));
      return true;
    },
    [virtual, count, virtualizer],
  );
  if (!virtual) return { ref, scrollToIndex, indices: Array.from({ length: count }, (_, i) => i), padTop: 0, padBottom: 0 };
  const items = virtualizer.getVirtualItems();
  const first = items[0];
  const last = items.at(-1);
  return {
    ref,
    scrollToIndex,
    indices: items.map((i) => i.index),
    padTop: first ? first.start - scrollMargin : 0,
    padBottom: last ? virtualizer.getTotalSize() - (last.end - scrollMargin) : 0,
  };
}
