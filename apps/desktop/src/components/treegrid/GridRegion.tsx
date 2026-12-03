import type { ComponentProps, ReactNode, Ref } from "react";

import { cn } from "@/lib/utils";

/**
 * A grid page's content column (MASTER §5, DEC-48): the page header row, then whatever sits
 * above the grid, then the grid region taking the rest of the window's height. Use it on a
 * route marked with `staticData: gridPage`.
 */
export function GridPage({ className, children }: { className?: string; children: ReactNode }) {
  return <section className={cn("flex min-h-0 flex-1 flex-col gap-4", className)}>{children}</section>;
}

/**
 * A grid's own scroll region (DEC-48): it fills the rest of the page and scrolls inside itself
 * on both axes, so sticky headers and columns hold and rows virtualize (MASTER §7). Its
 * `data-treegrid-scroll` lets the treegrid keyboard keep the horizontal position on row focus.
 */
export function GridRegion({
  className,
  ref,
  ...props
}: ComponentProps<"div"> & { ref?: Ref<HTMLDivElement> }) {
  return <div ref={ref} data-treegrid-scroll className={cn("min-h-0 flex-1 overflow-auto", className)} {...props} />;
}
