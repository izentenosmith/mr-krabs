import { createRoute } from "@tanstack/react-router";

import { DashboardPage } from "@/features/dashboard/DashboardPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/`: Resumen, the home (MASTER §5.4 lists it first; Q-ui-calendar-dashboard-2). */
export const homeRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/",
  component: DashboardPage,
});
