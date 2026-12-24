import { createRoute } from "@tanstack/react-router";

import { BudgetPage } from "@/features/budget/BudgetPage";
import { gridPage } from "@/routes/grid-page";
import { appLayoutRoute } from "@/routes/tree";

/** `/budget`: Presupuesto, the plan-vs-real matrix (pages/budget.md). */
export const budgetRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/budget",
  component: BudgetPage,
  staticData: gridPage, // the matrix scrolls in its own bounded region (DEC-48)
});
