import type { ComponentProps, ReactNode, Ref } from "react";

import { cn } from "@/lib/utils";

/**
 * A grid page's content column (MASTER §5, DEC-48): the page header row, then whatever sits
 * above the grid, then the grid region taking the rest of the window's height. Use it on a
 * route marked with `staticData: gridPage`.
 */
export function GridPage({
  className,
  children,
  lensRegion,
}: {
  className?: string;
  children: ReactNode;
  /** A lens page: a lens switch swaps its content (MASTER §5.1, `data-lens-region`). */
  lensRegion?: boolean;
}) {
  return (
    <section data-lens-region={lensRegion || undefined} className={cn("flex min-h-0 flex-1 flex-col gap-4", className)}>
      {children}
    </section>
  );
}

/**
 * A grid's own scroll region (DEC-48): it fills the rest of the page and scrolls inside itself
 * on both axes, so sticky headers and columns hold and rows virtualize (MASTER §7). Its
 * `data-treegrid-scroll` lets the treegrid keyboard keep the horizontal position on row focus.
 *
 * It only has a height inside a `GridPage` on a route marked `staticData: gridPage`, and every
 * wrapper between `GridPage` and the region must also be `flex min-h-0 flex-1 flex-col` (a
 * shadcn `CardContent` is not): an unbounded parent lets it grow to its content again.
 */
export function GridRegion({
  className,
  ref,
  ...props
}: ComponentProps<"div"> & { ref?: Ref<HTMLDivElement> }) {
  return (
    <div
      ref={ref}
      {...props}
      data-treegrid-scroll
      // The region's own classes come last: a caller can add classes (a border, a background),
      // but in the min-height, flex and overflow groups the region's win (tailwind-merge keeps
      // the last of a conflict). Inline `style` is not guarded.
      className={cn(className, "min-h-0 flex-1 overflow-auto")}
    />
  );
}
