import { useCallback, useEffect, useRef } from "react";

/**
 * Focus after a dialog's successful save or delete (MASTER §7.3 R6, M4/DEC-112): the dialog
 * closes and focus rests on its opener while the list refetches; once the refetched list is
 * on screen, focus moves to the target row (by id), else the next row that was below it,
 * else the previous one, else `fallback` (R11 a, c–d). If the user moved focus meanwhile,
 * nothing moves (R10). A cancelled dialog is not armed: the dialog returns focus itself.
 *
 * `ids` are the list's row ids in order; `updatedAt` changes when a fetch lands (TanStack
 * Query's `dataUpdatedAt`); `focusId` focuses a row and says whether it was on screen.
 */
export function useFocusAfterRefetch(
  ids: readonly string[],
  updatedAt: number,
  focusId: (id: string) => boolean,
) {
  const pending = useRef<{
    target?: string;
    order: readonly string[];
    from: number;
    opener: Element | null;
    fallback: () => void;
  } | null>(null);
  const latest = useRef({ ids, updatedAt });
  latest.current = { ids, updatedAt };

  /** Call when a save or delete succeeded, before its dialog closes. */
  const arm = useCallback((target: string | undefined, opener: Element | null, fallback: () => void) => {
    pending.current = { target, order: latest.current.ids, from: latest.current.updatedAt, opener, fallback };
  }, []);

  /**
   * The closing dialog's `onCloseAutoFocus`: after a success focus stays on the opener while
   * the refetch runs (the dialog's own return would land later and steal the moved focus).
   */
  const onCloseAutoFocus = useCallback((event: Event) => {
    const p = pending.current;
    if (!p) return; // cancelled: the dialog returns focus to its opener
    event.preventDefault();
    if (p.opener instanceof HTMLElement && p.opener.isConnected && !userMoved(p.opener)) p.opener.focus();
  }, []);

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

  return { arm, onCloseAutoFocus };
}

/**
 * Whether focus is somewhere the user put it: not the page body, not the opener, not an
 * element gone with the closed dialog (R10).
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
