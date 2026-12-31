import type { ComponentProps } from "react";

import { Button } from "@/components/ui/button";

/**
 * A button while its write is in flight (MASTER §7.3 R4, DEC-115): it stays focusable and
 * is `aria-disabled` (never the native `disabled`, which drops focus to the body), dimmed by
 * Button, and a press does nothing, a submit included. The press still lands on the button, so
 * it can't move focus to what is behind it; nor does the button give focus up (WebKit moves it).
 * A mouse press that starts the write focuses the button first: WebKit, the Mac app's engine,
 * gives a pressed button none, so there would be none to keep (X-1023).
 */
export function LockedButton({ locked, onClick, onMouseDown, ...props }: ComponentProps<typeof Button> & { locked: boolean }) {
  return (
    <Button
      {...props}
      aria-disabled={locked || undefined}
      onMouseDown={(e) => {
        if (locked) e.preventDefault();
        else onMouseDown?.(e);
      }}
      onClick={(e) => {
        if (locked) return e.preventDefault();
        // `detail` is 0 for a click that is no press: Enter in a field, whose focus stays there.
        if (e.detail > 0 && document.activeElement !== e.currentTarget) e.currentTarget.focus({ preventScroll: true });
        onClick?.(e);
      }}
    />
  );
}
