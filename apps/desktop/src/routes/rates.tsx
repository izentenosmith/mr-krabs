import { createRoute, useNavigate } from "@tanstack/react-router";

import { RatesPage } from "@/features/rates/RatesPage";
import { appLayoutRoute } from "@/routes/tree";

/** `?currency=USD`: the currency shown (rates.md); report notes link here with it preselected. */
export interface RatesSearch {
  currency?: string;
}

/** `/rates`: Tasas de cambio (rates.md), a window-scrolled page. */
export const ratesRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/rates",
  validateSearch: (search: Record<string, unknown>): RatesSearch =>
    typeof search.currency === "string" ? { currency: search.currency } : {},
  component: RatesRoute,
});

function RatesRoute() {
  const { currency } = ratesRoute.useSearch();
  const navigate = useNavigate();
  return (
    <RatesPage
      requested={currency}
      // A view setting, not a place: choosing another currency replaces the history entry.
      onChoose={(next) => void navigate({ to: "/rates", search: { currency: next }, replace: true })}
    />
  );
}
