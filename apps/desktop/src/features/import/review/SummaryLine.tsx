import type { RefObject } from "react";
import { useTranslation } from "react-i18next";
import type { ImportBatchDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/components/LockedButton";

import type { Lock } from "../ImportProvider";

/** File, account and period, or a workbook's year, and how many rows still hold Commit back. */
export function SummaryLine({
  batch,
  account,
  leftId,
  lock,
  change,
  onChange,
}: {
  batch: ImportBatchDto;
  account?: string;
  /** Names the line that says what is left, the primary's reason. */
  leftId: string;
  lock: Lock;
  change: RefObject<HTMLButtonElement | null>;
  onChange: () => void;
}) {
  const isWorkbook = batch.kind === "workbook";
  const { t } = useTranslation();
  const dates = usePeriodNames();
  const { unresolved } = batch.counts;
  const rest = [
    !isWorkbook && batch.periodStart && batch.periodEnd && dates.range(batch.periodStart, batch.periodEnd),
    batch.suggestedCount > 0 && t("import.review.suggested", { count: batch.suggestedCount }),
  ].filter(Boolean);
  return (
    <div className="text-muted-foreground flex items-center justify-between gap-4 text-sm">
      <div {...CUT_ROW} className="flex min-w-0 items-center gap-1.5">
        <CutText className="min-w-0">{batch.fileName}</CutText>
        <span aria-hidden>·</span>
        {isWorkbook && <span className="shrink-0">{t("import.workbook.pageTitle", { year: batch.year ?? "" })}</span>}
        {!isWorkbook && account && <CutText className="max-w-48 shrink-0">{account}</CutText>}
        {/* The way to the workbook's page changes nothing. */}
        <LockedButton {...(isWorkbook ? { locked: false } : lock)} ref={change} variant="ghost" size="sm" className="text-foreground -my-1.5 shrink-0" onClick={onChange}>
          {t(isWorkbook ? "import.review.seeBook" : "import.review.change")}
        </LockedButton>
        {rest.length > 0 && <span className="shrink-0">· {rest.join(" · ")}</span>}
      </div>
      {unresolved > 0 && (
        <p id={leftId} className="text-foreground shrink-0">
          {t("import.review.left", { count: unresolved })}
        </p>
      )}
    </div>
  );
}
