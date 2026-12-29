import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Info, MoreHorizontal } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type ImportFilter } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { GridPage } from "@/components/treegrid/GridRegion";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { ConfirmDialog } from "@/features/recurring/ConfirmDialog";
import { isNotImplemented } from "@/lib/api-errors";

import { useLockedWhileRunning, useRunningImport } from "./ImportProvider";
import { importQuery, refreshImports } from "./queries";
import { ReadAgainDialog } from "./ReadAgainDialog";
import { RetryArea } from "./RetryArea";
import { Review } from "./review/Review";

/** `/import/{batchId}`: every row of a file, decided before it is recorded (pages/importar.md "Revisar importación"). */
export function ReviewPage({ batchId, filter }: { batchId: string; filter?: ImportFilter }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const loadingId = useId();
  const { alreadyOpen, watch, committed, batchId: runs } = useRunningImport();
  const lock = useLockedWhileRunning();
  const review = useQuery(importQuery(batchId));
  const batch = review.data;
  const [isDiscarding, setDiscarding] = useState(false);
  const [primarySlot, setPrimarySlot] = useState<HTMLElement | null>(null);
  const [isReadingAgain, setReadingAgain] = useState(false);
  const menu = useRef<HTMLButtonElement>(null);
  /** This page ended it, and knows. */
  const hasEnded = useRef(false);
  useEffect(watch, [watch]);

  /** Already recorded as the page opened: the user came back to it. */
  const [wasRecorded] = useState(committed === batchId);
  const isOurs = committed === batchId && !wasRecorded;
  // Discarded, committed or undone, here or in another window, or an address no review can have. The last copy stays after a
  // refused refetch. While this window records it, the end is for Commit to tell.
  const isRefused = review.isError && (ApiError.from(review.error).code === "NOT_FOUND" || (!batch && ApiError.from(review.error).code === "VALIDATION"));
  const isGone = runs !== batchId && ((batch && batch.status !== "staged") || isRefused);
  useEffect(() => {
    if (!isGone || isOurs || hasEnded.current) return;
    toast.error(t("import.gone"), { id: `import-gone-${batchId}` });
    void navigate({ to: "/import", replace: true });
  }, [isGone, isOurs, batchId, navigate, t]);

  const discard = async () => {
    try {
      await api.import.discard(batchId);
    } catch (raw) {
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
    }
    hasEnded.current = true;
    setDiscarding(false);
    void refreshImports(qc);
    void navigate({ to: "/import", replace: true });
  };

  // It opens on what is left to do, and stays there until the user chooses another.
  const [opensOn, setOpensOn] = useState<ImportFilter>();
  if (batch && !opensOn) setOpensOn(batch.counts.unresolved > 0 ? "unresolved" : "all");
  const shown = filter ?? opensOn;

  // Only a PDF has sums of its own, or none found.
  const hasColumns = batch?.kind === "statement" && batch.checks?.length === 0;
  const isOpen = batch !== undefined && !isGone;
  return (
    <GridPage className="gap-3">
      <header className="flex min-h-11 shrink-0 items-center gap-2">
        <PageTitle takeLostFocus>{t("import.reviewTitle")}</PageTitle>
        <div className="ml-auto flex min-w-0 items-center gap-2">
          {isOpen && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button ref={menu} variant="ghost" size="icon" aria-label={t("import.review.more")}>
                  <MoreHorizontal aria-hidden />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {hasColumns && (
                  <DropdownMenuItem
                    aria-disabled={lock.locked || undefined}
                    aria-describedby={lock["aria-describedby"]}
                    className="aria-disabled:opacity-50"
                    onSelect={(e) => (lock.locked ? e.preventDefault() : setReadingAgain(true))}
                  >
                    {t("import.review.otherColumns")}
                  </DropdownMenuItem>
                )}
                <DropdownMenuItem
                  variant="destructive"
                  aria-disabled={lock.locked || undefined}
                  aria-describedby={lock["aria-describedby"]}
                  className="aria-disabled:opacity-50"
                  onSelect={(e) => (lock.locked ? e.preventDefault() : setDiscarding(true))}
                >
                  {t("import.discard.menu")}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          )}
          {!batch && (
            <Button aria-disabled aria-describedby={loadingId} className="aria-disabled:opacity-50">
              {t("import.review.commitLoading")}
            </Button>
          )}
          <div ref={setPrimarySlot} className="contents" />
        </div>
      </header>
      {alreadyOpen?.batchId === batchId && (
        <div role="status" className="text-muted-foreground flex items-start gap-2 text-sm">
          <Info aria-hidden className="mt-0.5 size-4 shrink-0" />
          <p>
            <span>{t("import.alreadyOpen")}</span> {alreadyOpen.hasSheets && <span>{t("import.alreadyOpenSheets")}</span>}
          </p>
        </div>
      )}
      {isOpen && batch.kind === "statement" ? (
        primarySlot && shown && <Review batch={batch} review={review} filter={shown} primarySlot={primarySlot} isCovered={isReadingAgain || isDiscarding} />
      ) : (
        <>
          {isOpen && <p className="text-muted-foreground text-sm break-words">{batch.fileName}</p>}
          {/* A workbook's review, until U4. */}
          {isOpen && <NotAvailable className="justify-center rounded-lg border p-8" />}
          <div id={loadingId}>
            {review.isPending && (
              <p aria-busy className="text-muted-foreground text-sm">
                {t("shell.loading")}
              </p>
            )}
            <RetryArea isBusy={review.isFetching}>
              {review.isError &&
                !batch &&
                !isGone &&
                (isNotImplemented(review.error) ? <NotAvailable /> : <LoadError error={review.error} onRetry={() => void review.refetch()} />)}
            </RetryArea>
          </div>
        </>
      )}
      {isReadingAgain && batch && <ReadAgainDialog batch={batch} filter={shown} onClose={() => setReadingAgain(false)} focusOpener={() => menu.current?.focus()} />}
      {isDiscarding && (
        <ConfirmDialog
          title={t("import.discard.title")}
          body={t("import.discard.body")}
          cancelLabel={t("import.cancel")}
          submitLabel={t("import.discard.submit")}
          destructive
          onCancel={() => setDiscarding(false)}
          onConfirm={discard}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (!hasEnded.current) menu.current?.focus();
          }}
        />
      )}
    </GridPage>
  );
}
