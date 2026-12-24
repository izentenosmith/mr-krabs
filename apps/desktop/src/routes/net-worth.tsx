import { createRoute } from "@tanstack/react-router";

import { NetWorthPage } from "@/features/net-worth/NetWorthPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/net-worth`: Patrimonio (net-worth.md), a window-scrolled page. */
export const netWorthRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/net-worth",
  component: NetWorthPage,
});
