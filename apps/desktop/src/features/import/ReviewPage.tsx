import { useEffect, useId, useRef, useState } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { ImportFilter } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { GridPage } from "@/components/treegrid/GridRegion";
import { Button } from "@/components/ui/button";
import { isNotImplemented } from "@/lib/api-errors";

import { ReadAgainDialog } from "./ReadAgainDialog";
import { RetryArea } from "./RetryArea";
import { Review } from "./review/Review";
import { AlreadyOpenNote, DiscardReview, LockedItem, ReviewMenu } from "./ReviewParts";
import "./history";
import { useOpenReview } from "./useOpenReview";
import { isUnprepared } from "./workbook/labels";

/** `/import/{batchId}`: every row of a file, decided before it is recorded (pages/importar.md "Revisar importación"). */
export function ReviewPage({ batchId, filter }: { batchId: string; filter?: ImportFilter }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const loadingId = useId();
  const { review, batch, isGone, discard, hasEnded } = useOpenReview(batchId);
  const [isDiscarding, setDiscarding] = useState(false);
  const [primarySlot, setPrimarySlot] = useState<HTMLElement | null>(null);
  const [isReadingAgain, setReadingAgain] = useState(false);
  const menu = useRef<HTMLButtonElement>(null);
  const isOpen = batch !== undefined && !isGone;
  const isForItsPage = isOpen && isUnprepared(batch);
  const wasShown = useRef(false);
  useEffect(() => {
    if (isForItsPage) void navigate({ to: "/import/$batchId/workbook", params: { batchId }, replace: true, state: { isFromReview: wasShown.current } });
    else if (isOpen) wasShown.current = true;
  }, [isForItsPage, isOpen, batchId, navigate]);

  // It opens on what is left to do, and stays there until the user chooses another.
  const [opensOn, setOpensOn] = useState<ImportFilter>();
  if (batch && !opensOn) setOpensOn(batch.counts.unresolved > 0 ? "unresolved" : "all");
  const shown = filter ?? opensOn;

  // Only a PDF has sums of its own, or none found.
  const isReady = isOpen && !isForItsPage;
  const hasColumns = batch?.kind === "statement" && batch.checks?.length === 0;
  return (
    <GridPage className="gap-3">
      <header className="flex min-h-11 shrink-0 items-center gap-2">
        <PageTitle takeLostFocus>{t("import.reviewTitle")}</PageTitle>
        <div className="ml-auto flex min-w-0 items-center gap-2">
          {isOpen && (
            <ReviewMenu button={menu}>
              {hasColumns && <LockedItem onSelect={() => setReadingAgain(true)}>{t("import.review.otherColumns")}</LockedItem>}
              <LockedItem destructive onSelect={() => setDiscarding(true)}>
                {t("import.discard.menu")}
              </LockedItem>
            </ReviewMenu>
          )}
          {!batch && (
            <Button aria-disabled aria-describedby={loadingId} className="aria-disabled:opacity-50">
              {t("import.review.commitLoading")}
            </Button>
          )}
          <div ref={setPrimarySlot} className="contents" />
        </div>
      </header>
      <AlreadyOpenNote batchId={batchId} />
      {isReady ? (
        primarySlot && shown && <Review batch={batch} review={review} filter={shown} primarySlot={primarySlot} isCovered={isReadingAgain || isDiscarding} />
      ) : (
        isOpen && <p className="text-muted-foreground text-sm break-words">{batch.fileName}</p>
      )}
      {/* It stays when the review is here: a retry that worked gives focus to the title. */}
      <div id={loadingId} className={isReady ? "contents" : undefined}>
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
      {isReadingAgain && batch && <ReadAgainDialog batch={batch} filter={shown} onClose={() => setReadingAgain(false)} focusOpener={() => menu.current?.focus()} />}
      {isDiscarding && <DiscardReview discard={discard} hasEnded={hasEnded} menu={menu} onClose={() => setDiscarding(false)} />}
    </GridPage>
  );
}
