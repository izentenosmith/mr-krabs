import type { ComponentProps } from "react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

/**
 * A dialog button while its write is in flight (MASTER §7.3 R4, DEC-115): it stays focusable and
 * is `aria-disabled` (never the native `disabled`, which drops focus to the body), looks as
 * Button's `disabled:` styles do, and a press does nothing, a submit included.
 */
export function LockedButton({ locked, className, onClick, ...props }: ComponentProps<typeof Button> & { locked: boolean }) {
  return (
    <Button
      {...props}
      className={cn("aria-disabled:pointer-events-none aria-disabled:opacity-50", className)}
      aria-disabled={locked || undefined}
      onClick={(e) => {
        if (locked) e.preventDefault();
        else onClick?.(e);
      }}
    />
  );
}
