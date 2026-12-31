import { createRoute } from "@tanstack/react-router";
import type { ImportFilter } from "@mr-krabs/api-client";

import { ColumnsPage } from "@/features/import/ColumnsPage";
import { ImportPage } from "@/features/import/ImportPage";
import { FILTERS } from "@/features/import/review/queries";
import { ReviewPage } from "@/features/import/ReviewPage";
import { WorkbookPage } from "@/features/import/workbook/WorkbookPage";
import { gridPage } from "@/routes/grid-page";
import { appLayoutRoute } from "@/routes/tree";

const getParentRoute = () => appLayoutRoute;

export const importRoute = createRoute({ getParentRoute, path: "/import", component: ImportPage });

/** The file's path is never in the URL (pages/importar.md): without it, the page goes back to Importar. */
export const importColumnsRoute = createRoute({ getParentRoute, path: "/import/columns", component: ColumnsPage });

/** `filter`: the rows the review shows; one that doesn't exist is dropped. */
const validateSearch = (search: Record<string, unknown>): { filter?: ImportFilter } => ({
  filter: FILTERS.find((f) => f === search.filter),
});

function ReviewRoutePage() {
  const { batchId } = importReviewRoute.useParams();
  const { filter } = importReviewRoute.useSearch();
  return <ReviewPage key={batchId} batchId={batchId} filter={filter} />;
}
export const importReviewRoute = createRoute({
  getParentRoute,
  path: "/import/$batchId",
  validateSearch,
  // The rows scroll inside their own region (pages/importar.md "Scrolling").
  staticData: gridPage,
  component: ReviewRoutePage,
});

function WorkbookRoutePage() {
  const { batchId } = importWorkbookRoute.useParams();
  return <WorkbookPage key={batchId} batchId={batchId} />;
}
export const importWorkbookRoute = createRoute({ getParentRoute, path: "/import/$batchId/workbook", component: WorkbookRoutePage });
