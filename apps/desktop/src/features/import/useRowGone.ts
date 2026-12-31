import { useEffect, useRef, type FocusEvent } from "react";

/**
 * MASTER §7.3 R11: a refresh the user didn't ask for took away the row that had focus. It goes to the next row, else the
 * one before, else `fallback`. `ids` are the list's rows that can take it, in order. The handlers go on what holds the list.
 */
export function useRowGone(ids: readonly string[], focusRow: (id: string) => boolean, fallback: () => void) {
  /** The row with focus, or whose menu is open. */
  const held = useRef<string | null>(null);
  const before = useRef(ids);
  useEffect(() => {
    const order = before.current;
    before.current = ids;
    const at = held.current === null ? -1 : order.indexOf(held.current);
    if (at < 0 || ids.includes(held.current!)) return;
    held.current = null;
    if (document.activeElement !== document.body) return; // the user moved it
    const near = [...order.slice(at), ...order.slice(0, at).reverse()].find((id) => ids.includes(id));
    if (near === undefined || !focusRow(near)) fallback();
  }, [ids]); // eslint-disable-line react-hooks/exhaustive-deps -- runs when the rows change
  // React tells of no blur when the list itself goes: focus somewhere else does.
  useEffect(() => {
    const onFocusIn = (e: globalThis.FocusEvent) => {
      const row = (e.target as Element).closest("li")?.querySelector<HTMLElement>("[data-row-focus]")?.dataset.rowFocus;
      if (row !== held.current && !(e.target as Element).closest("[role=menu]")) held.current = null;
    };
    document.addEventListener("focusin", onFocusIn, true);
    return () => document.removeEventListener("focusin", onFocusIn, true);
  }, []);
  return {
    onFocus: (e: FocusEvent) => {
      const row = e.target.closest("li")?.querySelector<HTMLElement>("[data-row-focus]");
      if (row) held.current = row.dataset.rowFocus!;
    },
    onBlur: (e: FocusEvent) => {
      // React tells of no blur when it removes the element, and another window's focus leaves this one's where it was.
      if (e.relatedTarget?.closest("[role=menu]") || document.activeElement === e.target) return;
      held.current = null;
    },
  };
}
