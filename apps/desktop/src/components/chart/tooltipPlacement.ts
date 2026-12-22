/**
 * MASTER §8 tooltip placement (DEC-127): anchored at `p`% across the plot and shifted by the same
 * fraction of its own width, so it always covers its point and never leaves the plot —
 * left-aligned on the first point, right-aligned on the last. `p` is a layout fraction (0–100),
 * never a money value. Pair it with `w-max max-w-full` inside a box that spans the plot.
 */
export function tooltipPlacement(p: number) {
  return { left: `${p}%`, transform: `translateX(-${p}%)` };
}

/** A line's point scale: the first point at 0, the last at 100, a single point centred. */
export const pointPercent = (index: number, count: number) => (count > 1 ? (index / (count - 1)) * 100 : 50);

/** A bar chart's band centre. */
export const bandPercent = (index: number, count: number) => ((index + 0.5) / count) * 100;
