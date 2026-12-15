import { createRoute } from "@tanstack/react-router";

import { CategoriesPage } from "@/features/categories/CategoriesPage";
import { gridPage } from "@/routes/grid-page";
import { appLayoutRoute } from "@/routes/tree";

/** `/categories`, a screen inside the app shell (pages/categories.md). */
export const categoriesRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/categories",
  staticData: gridPage,
  component: CategoriesPage,
});
