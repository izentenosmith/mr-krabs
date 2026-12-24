import { createRoute } from "@tanstack/react-router";

import { SettleUpPage } from "@/features/settle-up/SettleUpPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/settle-up`: Liquidar cuentas (pages/settle-up.md), a window-scrolled page, lens-independent. */
export const settleUpRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/settle-up",
  component: SettleUpPage,
});
