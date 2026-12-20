import { useLayoutEffect, useRef } from "react";

import { focusPageTitle } from "@/lib/page-focus";

/**
 * Where focus rests once a Recurrentes dialog closes, while the reads it caused refetch (R6, R10,
 * R11 d): on the dialog's opener, else the page title; never the body. Focus already somewhere (a
 * target placed, or moved by the user) stays.
 *
 * `openers` are the open dialogs' openers, bottom to top (a confirm over the editor last);
 * `reads` the data whose refetch can remove a focused control, with `settled` once neither
 * fetches; `refetching` says whether they fetch now (a stable callback). Returns `restOn`, each dialog's
 * `onCloseAutoFocus`, and `onFocus` for the page root.
 */
export function useFocusRest(
  openers: readonly (HTMLElement | null | undefined)[],
  reads: { rules: unknown; since: unknown; settled: boolean },
  refetching: () => boolean,
) {
  /** The page control focus was last on, and whether the reads after a close are still in flight. */
  const tracked = useRef<HTMLElement | null>(null);
  const armed = useRef(false);
  const rest = (opener: HTMLElement) => {
    const active = document.activeElement;
    if (active && active !== document.body && active.isConnected) return;
    tracked.current = opener;
    armed.current = refetching();
    if (opener.isConnected) opener.focus();
    else focusPageTitle();
  };

  // The commit that removes a dialog already rests focus on its opener, before the browser paints
  // the body; Radix's close focus (restOn) only follows it. A dialog opening over another is not a
  // close; the top one closing is (the confirm over the editor rests on the editor's Eliminar).
  // When several close at once, the first opener still shown takes focus.
  const shown = openers.filter((o): o is HTMLElement => !!o);
  const lastShown = useRef<HTMLElement[]>([]);
  useLayoutEffect(() => {
    const closed = lastShown.current.filter((o) => !shown.includes(o));
    lastShown.current = shown;
    const opener = closed.find((o) => o.isConnected) ?? closed[0];
    if (opener) rest(opener);
  });

  // While those reads are in flight, one that settles before the other can remove the control
  // focus is on (the opener's row, or another control in it the user moved to): focus rests on
  // the title then, until the target. Once they settle, later refetches leave focus alone.
  useLayoutEffect(() => {
    if (!armed.current) return;
    const focused = tracked.current;
    if (focused && !focused.isConnected && document.activeElement === document.body) focusPageTitle();
    if (!refetching()) armed.current = false;
  }, [reads.rules, reads.since, reads.settled, refetching]);

  return {
    /** A dialog's `onCloseAutoFocus`, which Radix calls in a timeout after the dialog unmounts. */
    restOn: (opener: HTMLElement) => (event: Event) => {
      event.preventDefault(); // Radix would focus a trigger these dialogs do not have: the body
      rest(opener);
    },
    onFocus: (event: { target: EventTarget }) => {
      tracked.current = event.target as HTMLElement;
    },
  };
}
