import { useCallback, useEffect, useRef } from "react";

import { whenUncovered } from "@/lib/cover";

/**
 * Focus around a page's dialogs (MASTER §7.3 R6, M4/DEC-112):
 * - `opened()` when a dialog opens remembers its opener (the focused element, or the one given: a
 *   menu item is gone once its menu closes); `closed()` when it closes, for any
 *   reason, gives focus back to that opener once the dialog is gone (R11 b) — explicitly, as
 *   Radix's own return focus does not land when the whole dialog unmounts (as CategoriesPage
 *   does, F15/F21);
 * - `arm(target, fallback)` after a successful save or delete: once the refetched list is on
 *   screen, focus moves from the opener to the target row (by id), else the row that was
 *   below it, else the one above, else `fallback` (R11 a, c–d).
 * If the user moved focus meanwhile, nothing moves (R10).
 *
 * `ids` are the list's row ids in order; `updatedAt` changes when a fetch lands (TanStack
 * Query's `dataUpdatedAt`); `focusId` focuses a row and says whether it was on screen.
 */
export function useFocusAfterRefetch(
  ids: readonly string[],
  updatedAt: number,
  focusId: (id: string) => boolean,
) {
  const opener = useRef<Element | null>(null);
  const pending = useRef<{
    target?: string;
    order: readonly string[];
    from: number;
    opener: Element | null;
    fallback: () => void;
  } | null>(null);
  const latest = useRef({ ids, updatedAt });
  latest.current = { ids, updatedAt };

  const opened = useCallback((from: Element | null = document.activeElement) => {
    opener.current = from;
  }, []);

  const arm = useCallback((target: string | undefined, fallback: () => void) => {
    const { ids: order, updatedAt: from } = latest.current;
    pending.current = { target, order, from, opener: opener.current, fallback };
  }, []);

  const closed = useCallback(() => {
    const el = opener.current;
    // After the dialog unmounts and after the press that closed it (a click outside could
    // still move focus to the body on mousedown).
    setTimeout(() => {
      whenUncovered(() => {
        if (el instanceof HTMLElement && el.isConnected && !userMoved(el)) el.focus();
      });
    }, 0);
  }, []);

  /** The dialog's `onCloseAutoFocus`: `closed()` owns the return, so Radix's is skipped. */
  const onCloseAutoFocus = useCallback((event: Event) => event.preventDefault(), []);

  useEffect(() => {
    const p = pending.current;
    if (!p || updatedAt === p.from) return;
    pending.current = null;
    if (userMoved(p.opener)) return;
    if (p.target !== undefined && focusId(p.target)) return;
    const at = p.target === undefined ? -1 : p.order.indexOf(p.target);
    if (at >= 0) {
      const live = new Set(ids);
      const next = p.order.slice(at + 1).find((id) => live.has(id));
      const prev = p.order.slice(0, at).reverse().find((id) => live.has(id));
      for (const id of [next, prev]) if (id !== undefined && focusId(id)) return;
    }
    p.fallback();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when a fetch lands
  }, [updatedAt]);

  return { opened, arm, closed, onCloseAutoFocus };
}

/**
 * Whether focus is somewhere the user put it: not the page body, not the opener, not an
 * element inside a dialog or gone with the closed one (R10).
 */
function userMoved(opener: Element | null) {
  const active = document.activeElement;
  return (
    !!active &&
    active !== document.body &&
    active !== opener &&
    active.isConnected &&
    !active.closest('[role="dialog"]')
  );
}
