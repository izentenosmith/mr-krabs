import type { CSSProperties } from "react";

/**
 * A focused treegrid row draws MASTER §5's ring on its cells, not on the `<tr>`: cell
 * backgrounds (sticky ones included) paint over anything drawn on the row (kit F10). The row
 * carries `group/row`; the table sets `ROW_RING_STYLE`, the ring color at 50%. Shared by
 * `ReportGrid` and the Categories tree (Q-ui-categories-9).
 */
export const ROW_RING_STYLE = {
  ["--row-ring" as string]: "color-mix(in oklab, var(--color-ring) 50%, transparent)",
} as CSSProperties;

export type RowRingEdge = "first" | "middle" | "last" | "only";

/** The ring's part on a cell, by the cell's place in its row. */
export const rowRing = (edge: RowRingEdge) =>
  ({
    first:
      "group-focus-visible/row:shadow-[inset_3px_0_0_0_var(--row-ring),inset_0_3px_0_0_var(--row-ring),inset_0_-3px_0_0_var(--row-ring)]",
    middle: "group-focus-visible/row:shadow-[inset_0_3px_0_0_var(--row-ring),inset_0_-3px_0_0_var(--row-ring)]",
    last: "group-focus-visible/row:shadow-[inset_-3px_0_0_0_var(--row-ring),inset_0_3px_0_0_var(--row-ring),inset_0_-3px_0_0_var(--row-ring)]",
    only: "group-focus-visible/row:shadow-[inset_0_0_0_3px_var(--row-ring)]",
  })[edge];
