import { createRoute } from "@tanstack/react-router";

import { RecurringPage } from "@/features/recurring/RecurringPage";
import { appLayoutRoute } from "@/routes/tree";

/** `/recurring`: Recurrentes (pages/recurring.md), a window-scrolled page (R1). */
export const recurringRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/recurring",
  component: RecurringPage,
});
