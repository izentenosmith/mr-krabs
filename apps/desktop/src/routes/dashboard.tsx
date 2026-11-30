import { createRoute } from "@tanstack/react-router";

import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/dashboard`: Resumen (dashboard.md), inside the app shell. */
export const dashboardRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/dashboard",
  component: DashboardPage,
});
