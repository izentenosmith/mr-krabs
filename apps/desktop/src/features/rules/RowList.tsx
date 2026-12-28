import { useCallback, useEffect, useRef, type HTMLAttributes, type LiHTMLAttributes, type ReactNode, type Ref, type RefObject } from "react";

import { CUT_ROW } from "@/components/CutText";
import { cn } from "@/lib/utils";
import { useWindowRows } from "@/lib/windowRows";

/** What a virtualized list gives its rows (`useWindowRows`, or the apply dialog's own). */
export interface RowWindow {
  ref: Ref<HTMLUListElement>;
  items: { index: number; padBefore: number }[];
  padBottom: number;
  measureRow?: (el: HTMLElement | null) => void;
}

/** A plain list whose rows may be only some of `items`: each says its place in the whole. */
export function Rows<T extends { id: string }>({
  window: w,
  items,
  children,
  className,
  ...list
}: { window: RowWindow; items: readonly T[]; children: (item: T, index: number) => ReactNode } & Omit<HTMLAttributes<HTMLUListElement>, "children">) {
  return (
    // `role`: WebKit drops the list role from a list without markers.
    <ul ref={w.ref} role="list" className={cn("flex flex-col", className)} style={{ paddingBottom: w.padBottom }} {...list}>
      {w.items.map(({ index, padBefore }) => {
        const item = items[index];
        if (!item) return null;
        const place: LiHTMLAttributes<HTMLLIElement> = { "aria-posinset": index + 1, "aria-setsize": items.length };
        return (
          <li
            key={item.id}
            ref={w.measureRow}
            data-window-index={index}
            {...place}
            {...CUT_ROW}
            style={{ marginTop: padBefore }}
            className="border-b last:border-b-0"
          >
            {children(item, index)}
          </li>
        );
      })}
    </ul>
  );
}

/** Brings the row with this id into the window; says whether it scrolled. */
type Reveal = (id: string) => boolean;
export type RevealRef = RefObject<Set<Reveal>>;

/** A row scrolled into view renders a frame or more later. */
const FIND_FRAMES = 5;

/**
 * Focus by row id on this page's lists. A row marks the control that takes it with
 * `data-row-focus={id}`; one outside the window is scrolled in first.
 */
export function useRowFocus() {
  const lists: RevealRef = useRef(new Set<Reveal>());
  const focusRow = useCallback((id: string) => {
    const attempt = () => {
      const el = document.querySelector<HTMLElement>(`[data-row-focus="${CSS.escape(id)}"]`);
      el?.focus();
      return !!el;
    };
    if (attempt()) return true;
    if (![...lists.current].some((reveal) => reveal(id))) return false;
    const later = (left: number) => {
      if (!attempt() && left > 0) requestAnimationFrame(() => later(left - 1));
    };
    requestAnimationFrame(() => later(FIND_FRAMES));
    return true;
  }, []);
  return { lists, focusRow };
}

/** A list that scrolls with the window and renders only the rows near it past 50. */
export function WindowList<T extends { id: string }>({
  items,
  rowHeight,
  lists,
  ...rest
}: {
  items: readonly T[];
  /** The first guess; each row takes the height it has. */
  rowHeight: number;
  lists: RevealRef;
  children: (item: T, index: number) => ReactNode;
} & Omit<HTMLAttributes<HTMLUListElement>, "children">) {
  const rowId = useCallback((index: number) => items[index]?.id ?? String(index), [items]);
  const rows = useWindowRows<HTMLUListElement>(items.length, rowHeight, rowId);
  const { scrollToIndex } = rows;
  useEffect(() => {
    const all = lists.current;
    const reveal: Reveal = (id) => {
      const at = items.findIndex((i) => i.id === id);
      return at >= 0 && scrollToIndex(at);
    };
    all.add(reveal);
    return () => void all.delete(reveal);
  }, [items, lists, scrollToIndex]);
  return <Rows window={rows} items={items} {...rest} />;
}
