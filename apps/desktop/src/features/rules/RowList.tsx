import { useCallback, useEffect, useRef, type HTMLAttributes, type LiHTMLAttributes, type ReactNode, type Ref, type RefObject } from "react";

import { CUT_ROW } from "@/components/CutText";
import { focusPageTitle } from "@/lib/page-focus";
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

/** A list as it is now: its rows' ids, and how to bring one into the window (says whether it scrolled). */
interface ShownList {
  ids: string[];
  reveal: (index: number) => boolean;
}
export type RevealRef = RefObject<Set<ShownList>>;

/** A row scrolled into view renders a frame or more later. */
const FIND_FRAMES = 5;

/**
 * Focus by row id on this page's lists. A row marks the control that takes it with
 * `data-row-focus={id}`; one outside the window is scrolled in first. If a refetch takes that row
 * meanwhile, the row now in its place takes focus, else `fallback`, the page's title by default
 * (MASTER §7.3 R11).
 */
export function useRowFocus(fallback: () => void = focusPageTitle) {
  const lists: RevealRef = useRef(new Set<ShownList>());
  const focusRow = (id: string): boolean => {
    const attempt = () => {
      const el = document.querySelector<HTMLElement>(`[data-row-focus="${CSS.escape(id)}"]`);
      el?.focus();
      return !!el;
    };
    if (attempt()) return true;
    const list = [...lists.current].find((l) => l.ids.includes(id));
    const at = list?.ids.indexOf(id) ?? -1;
    if (!list?.reveal(at)) return false;
    const before = document.activeElement;
    const later = (left: number) => {
      const active = document.activeElement;
      if (active !== before && active !== document.body) return; // the user moved it meanwhile (R10)
      if (attempt()) return;
      if (left > 0) return void requestAnimationFrame(() => later(left - 1));
      const next = lists.current.has(list) ? list.ids[Math.min(at, list.ids.length - 1)] : undefined;
      if (next === undefined || next === id || !focusRow(next)) fallback();
    };
    requestAnimationFrame(() => later(FIND_FRAMES));
    return true;
  };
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
  const shown = useRef<ShownList>({ ids: [], reveal: () => false });
  useEffect(() => {
    shown.current.ids = items.map((i) => i.id);
    shown.current.reveal = scrollToIndex;
  }, [items, scrollToIndex]);
  useEffect(() => {
    const all = lists.current;
    const list = shown.current;
    all.add(list);
    return () => void all.delete(list);
  }, [lists]);
  return <Rows window={rows} items={items} {...rest} />;
}
