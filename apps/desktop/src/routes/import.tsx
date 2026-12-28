import { createRoute } from "@tanstack/react-router";

import { ColumnsPage } from "@/features/import/ColumnsPage";
import { ImportPage } from "@/features/import/ImportPage";
import { ReviewPage } from "@/features/import/ReviewPage";
import { appLayoutRoute } from "@/routes/tree";

const getParentRoute = () => appLayoutRoute;

export const importRoute = createRoute({ getParentRoute, path: "/import", component: ImportPage });

/** The file's path is never in the URL (pages/importar.md): without it, the page goes back to Importar. */
export const importColumnsRoute = createRoute({ getParentRoute, path: "/import/columns", component: ColumnsPage });

function ReviewRoutePage() {
  const { batchId } = importReviewRoute.useParams();
  return <ReviewPage key={batchId} batchId={batchId} />;
}
export const importReviewRoute = createRoute({ getParentRoute, path: "/import/$batchId", component: ReviewRoutePage });
