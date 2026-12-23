import { useEffect, useRef, useState, type ComponentProps } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** Marks the row a `CutText` belongs to: its hover and focus drive the tooltip. */
export const CUT_ROW = { "data-cut-row": "" } as const;

// Whether the last input was a pointer press: focus that follows one (a click, a dialog closed by
// a click handing focus back to its row) is not keyboard focus, so it opens no tooltips (DEC-256).
let pointerLast = false;
if (typeof document !== "undefined") {
  document.addEventListener("pointerdown", () => (pointerLast = true), true);
  document.addEventListener("mousedown", () => (pointerLast = true), true);
  document.addEventListener("keydown", () => (pointerLast = false), true);
}

type Hint = { hover: boolean; focus: boolean; cut: boolean };
const same = (a: Hint, b: Hint) => a.hover === b.hover && a.focus === b.focus && a.cut === b.cut;

/**
 * A name that truncates with "…" and, when cut, shows its full text in a tooltip (MASTER §5.1,
 * DEC-247) above it:
 * - the pointer shows only the tooltip of the name under it; in a row with a single name, anywhere
 *   on the row counts (DEC-256);
 * - keyboard focus anywhere in its row shows every cut name's tooltip (DEC-256);
 * - Escape closes it, wherever focus is.
 * Its row is the nearest ancestor spread with `CUT_ROW`.
 */
export function CutText({
  children,
  className,
  ...rest
}: { children: string } & Omit<ComponentProps<"span">, "children">) {
  const ref = useRef<HTMLSpanElement>(null);
  const [hint, setHintState] = useState<Hint>({ hover: false, focus: false, cut: false });
  // A pointer crossing inside a row re-runs every name's handler: only a change re-renders.
  const setHint = (next: (h: Hint) => Hint) =>
    setHintState((h) => {
      const n = next(h);
      return same(h, n) ? h : n;
    });

  useEffect(() => {
    const el = ref.current;
    const row = el?.closest<HTMLElement>("[data-cut-row]");
    if (!el || !row) return;
    const cut = () => el.scrollWidth > el.clientWidth;
    const alone = () => row.querySelectorAll("[data-cut-text]").length === 1;
    const over = (e: Event) =>
      setHint((h) => ({ ...h, hover: alone() || el.contains(e.target as Node), cut: cut() }));
    const leave = () => setHint((h) => ({ ...h, hover: false }));
    const focusIn = () => {
      if (!pointerLast) setHint((h) => ({ ...h, focus: true, cut: cut() }));
    };
    const focusOut = (e: FocusEvent) => {
      if (!row.contains(e.relatedTarget as Node | null)) setHint((h) => ({ ...h, focus: false }));
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setHint((h) => ({ ...h, hover: false, focus: false }));
    };
    row.addEventListener("mouseover", over);
    row.addEventListener("mouseenter", over);
    row.addEventListener("mouseleave", leave);
    row.addEventListener("focusin", focusIn);
    row.addEventListener("focusout", focusOut);
    document.addEventListener("keydown", key);
    return () => {
      row.removeEventListener("mouseover", over);
      row.removeEventListener("mouseenter", over);
      row.removeEventListener("mouseleave", leave);
      row.removeEventListener("focusin", focusIn);
      row.removeEventListener("focusout", focusOut);
      document.removeEventListener("keydown", key);
    };
  }, []);

  return (
    // Driven by the row alone: Radix's own trigger closes would hide it while the row is hovered.
    <Tooltip open={(hint.hover || hint.focus) && hint.cut}>
      <TooltipTrigger asChild>
        <span ref={ref} data-cut-text="" className={cn("truncate", className)} {...rest}>
          {children}
        </span>
      </TooltipTrigger>
      {/* Above the text: beside it, it would cover the row's amount (DEC-247). */}
      <TooltipContent side="top" align="start">
        {children}
      </TooltipContent>
    </Tooltip>
  );
}
