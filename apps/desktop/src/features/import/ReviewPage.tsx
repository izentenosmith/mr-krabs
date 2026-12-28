import { useEffect } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useRuleData } from "@/features/rules/queries";
import { isNotImplemented } from "@/lib/api-errors";

import { useRunningImport } from "./ImportProvider";
import { importQuery } from "./queries";
import { RetryArea } from "./RetryArea";

/** `/import/{batchId}` until U2 builds the review: what it is about, and that the rest isn't here yet. */
export function ReviewPage({ batchId }: { batchId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const names = usePeriodNames();
  const { alreadyOpen } = useRunningImport();
  const { accounts } = useRuleData();
  const review = useQuery(importQuery(batchId));
  const batch = review.data;
  // Discarded, committed or undone, here or in another window.
  // The last copy stays after a refused refetch.
  const isGone = (batch && batch.status !== "staged") || (review.isError && ApiError.from(review.error).code === "NOT_FOUND");
  useEffect(() => {
    if (!isGone) return;
    toast.error(t("import.gone"), { id: `import-gone-${batchId}` });
    void navigate({ to: "/import", replace: true });
  }, [isGone, batchId, navigate, t]);

  const summary = batch && [
    batch.fileName,
    accounts.find((a) => a.id === batch.accountId)?.name,
    batch.periodStart && batch.periodEnd && names.range(batch.periodStart, batch.periodEnd),
  ];
  return (
    <section className="flex flex-col gap-4">
      <header className="flex min-h-11 items-center">
        <PageTitle takeLostFocus>{t("import.reviewTitle")}</PageTitle>
      </header>
      {alreadyOpen?.batchId === batchId && (
        <div role="status" className="text-muted-foreground flex items-start gap-2 text-sm">
          <Info aria-hidden className="mt-0.5 size-4 shrink-0" />
          <p>
            <span>{t("import.alreadyOpen")}</span> {alreadyOpen.hasSheets && <span>{t("import.alreadyOpenSheets")}</span>}
          </p>
        </div>
      )}
      {summary && !isGone && (
        <>
          <p className="text-muted-foreground text-sm break-words">{summary.filter(Boolean).join(" · ")}</p>
          <NotAvailable className="justify-center rounded-lg border p-8" />
        </>
      )}
      {review.isPending && (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      )}
      <RetryArea isBusy={review.isFetching}>
        {review.isError && !isGone && (isNotImplemented(review.error) ? <NotAvailable /> : <LoadError error={review.error} onRetry={() => void review.refetch()} />)}
      </RetryArea>
    </section>
  );
}
