import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";

import { cn } from "@/lib/utils";
import type { TransactionsSearch } from "@/routes/transactions";

/** A drill-down target: a category (with descendants) and one period (budget.md "Drill-down"). */
export type DrillDownSearch = Pick<TransactionsSearch, "categoryId" | "memberId"> &
  ({ month: string } | { day: string } | { year: string });

/**
 * A report cell's drill-down link to Transacciones: an amount, so `foreground` rather than
 * MASTER's `primary` links, underlined on hover and focus. `label` is its accessible name,
 * starting with what the cell shows.
 */
export function DrillDownLink({
  search,
  label,
  focusable = false,
  children,
}: {
  search: DrillDownSearch;
  label: string;
  /** Outside a report grid (a plain table): the link itself is a Tab stop with the focus ring. */
  focusable?: boolean;
  children: ReactNode;
}) {
  return (
    <Link
      to="/transactions"
      search={search}
      aria-label={label}
      // In a grid the cell holds the roving focus and Enter on it follows this link.
      tabIndex={focusable ? undefined : -1}
      // Underlined on hover, and while its own grid cell has keyboard focus (the link never
      // takes focus: the cell does, F11). Row focus (the <tr>) underlines nothing (F49).
      className={cn(
        "text-foreground underline-offset-2 outline-none hover:underline focus-visible:underline [td:focus-visible_&]:underline",
        focusable && "focus-visible:ring-focus-ring rounded-sm focus-visible:ring-[3px]",
      )}
    >
      {children}
    </Link>
  );
}
