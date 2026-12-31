import { createHashHistory, createRouter, type RouterHistory } from "@tanstack/react-router";

import { budgetRoute } from "@/routes/budget";
import { calendarRoute } from "@/routes/calendar";
import { cardRoute } from "@/routes/cards";
import { categoriesRoute } from "@/routes/categories";
import { homeRoute } from "@/routes/home";
import { importColumnsRoute, importReviewRoute, importRoute, importWorkbookRoute } from "@/routes/import";
import { netWorthRoute } from "@/routes/net-worth";
import { ratesRoute } from "@/routes/rates";
import { recurringRoute } from "@/routes/recurring";
import { rulesRoute } from "@/routes/rules";
import { settingsRoute } from "@/routes/settings";
import { settleUpRoute } from "@/routes/settle-up";
import { transactionsRoute } from "@/routes/transactions";
import { appLayoutRoute, rootRoute } from "@/routes/tree";

/**
 * Screens inside the app shell. ui-transactions (S7) adds its route here; its nav item goes
 * in `navItems` (routes/nav.ts).
 */
const appChildRoutes = [
  homeRoute,
  transactionsRoute,
  budgetRoute,
  calendarRoute,
  categoriesRoute,
  rulesRoute,
  importRoute,
  importColumnsRoute,
  importReviewRoute,
  importWorkbookRoute,
  recurringRoute,
  cardRoute,
  netWorthRoute,
  settleUpRoute,
  ratesRoute,
  settingsRoute,
];

const routeTree = rootRoute.addChildren([appLayoutRoute.addChildren(appChildRoutes)]);

/**
 * Hash history by default: the Tauri webview and the Vite dev server then serve the same
 * index.html for every route without any fallback configuration.
 */
export function createAppRouter(history: RouterHistory = createHashHistory()) {
  return createRouter({ routeTree, history });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>;
  }
}
