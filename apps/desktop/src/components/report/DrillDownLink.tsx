import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";

import type { TransactionsSearch } from "@/routes/transactions";

/** A drill-down target: a category (with descendants) and one period (budget.md "Drill-down"). */
export type DrillDownSearch = Pick<TransactionsSearch, "categoryId"> &
  ({ month: string } | { day: string } | { year: string });

/**
 * A report cell's drill-down link to Transacciones: an amount, so `foreground` rather than
 * MASTER's `primary` links, underlined on hover and focus. `label` is its accessible name,
 * starting with what the cell shows.
 */
export function DrillDownLink({
  search,
  label,
  children,
}: {
  search: DrillDownSearch;
  label: string;
  children: ReactNode;
}) {
  return (
    <Link
      to="/transactions"
      search={search}
      aria-label={label}
      // The grid cell holds the roving focus; Enter on it follows this link.
      tabIndex={-1}
      // Underlined on hover, and while its own grid cell has keyboard focus (the link never
      // takes focus: the cell does, F11). Row focus (the <tr>) underlines nothing (F49).
      className="text-foreground underline-offset-2 outline-none hover:underline focus-visible:underline [td:focus-visible_&]:underline"
    >
      {children}
    </Link>
  );
}
