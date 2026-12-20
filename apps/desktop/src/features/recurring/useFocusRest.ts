import { useLayoutEffect, useRef } from "react";

import { focusPageTitle } from "@/lib/page-focus";

/**
 * Where focus rests once a Recurrentes dialog closes, while the reads refetch (R6, R10, R11 d):
 * on the dialog's opener, else the page title; never the body. Focus already somewhere (a target
 * placed, or moved by the user) stays.
 *
 * `openerShown` is the open dialog's opener (null with none open); `reads` are the data whose
 * refetch can remove that opener. Returns `restOn`, each dialog's `onCloseAutoFocus`, and
 * `onFocus` for the page root: focus going anywhere but the opener ends the rest.
 */
export function useFocusRest(openerShown: HTMLElement | null, reads: { rules: unknown; since: unknown }) {
  const resting = useRef<HTMLElement | null>(null);
  const rest = (opener: HTMLElement) => {
    const active = document.activeElement;
    if (active && active !== document.body && active.isConnected) return;
    resting.current = opener;
    if (opener.isConnected) opener.focus();
    else focusPageTitle();
  };

  // The commit that removes a dialog already rests focus on its opener, before the browser paints
  // the body; Radix's close focus (restOn) only follows it. One dialog replacing another (the
  // editor's Eliminar opening its confirm) is not a close.
  const lastOpener = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const closed = lastOpener.current;
    lastOpener.current = openerShown;
    if (closed && !openerShown) rest(closed);
  });

  // A read that settles before the other can remove the opener's row (its occurrence posted, its
  // rule deleted): focus rests on the title then, until the target.
  useLayoutEffect(() => {
    const opener = resting.current;
    if (opener && !opener.isConnected && document.activeElement === document.body) focusPageTitle();
  }, [reads.rules, reads.since]);

  return {
    /** A dialog's `onCloseAutoFocus`, which Radix calls in a timeout after the dialog unmounts. */
    restOn: (opener: HTMLElement) => (event: Event) => {
      event.preventDefault(); // Radix would focus a trigger these dialogs do not have: the body
      rest(opener);
    },
    onFocus: (event: { target: EventTarget }) => {
      if (event.target !== resting.current) resting.current = null;
    },
  };
}
