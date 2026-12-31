import { useId } from "react";
import { useTranslation } from "react-i18next";
import { TriangleAlert } from "lucide-react";
import type { ApiError, ImportMonthDto } from "@mr-krabs/api-client";

import { FieldError } from "@/components/form/Field";
import { Card } from "@/components/ui/card";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { answerCopyKey } from "@/lib/api-errors";
import { focusPressed } from "@/lib/focusPressed";

import type { Lock } from "../ImportProvider";
import { useCount } from "../useCount";
import type { BookChanges } from "./useBookChanges";

/** "Meses": which months of the workbook come in. */
export function MonthsCard({
  months,
  changes: { busy, refused },
  lock,
  onChange,
}: {
  months: ImportMonthDto[];
  changes: Pick<BookChanges, "busy" | "refused">;
  lock: Lock;
  onChange: (period: string, isIncluded: boolean) => void;
}) {
  return (
    <Card className="gap-0 rounded-lg p-1 shadow-none">
      <ul role="list" className="flex flex-col">
        {months.map((month) => (
          <MonthRow key={month.period} month={month} isBusy={busy.has(month.period)} error={refused.get(month.period)} lock={lock} onChange={(isIncluded) => onChange(month.period, isIncluded)} />
        ))}
      </ul>
    </Card>
  );
}

function MonthRow({ month, isBusy, error, lock, onChange }: { month: ImportMonthDto; isBusy: boolean; error?: ApiError; lock: Lock; onChange: (isIncluded: boolean) => void }) {
  const { t } = useTranslation();
  const n = useCount();
  const names = usePeriodNames();
  const id = useId();
  const { rowCount, existingCount, isIncluded, sheetTotal } = month;
  const name = names.monthOnly(month.period);
  if (rowCount === 0)
    return (
      <li className="text-muted-foreground flex items-start gap-3 border-b p-2 text-sm last:border-b-0">
        <span className="w-32 shrink-0 pl-6">{name}</span>
        <span>{t("import.workbook.months.none")}</span>
      </li>
    );
  return (
    <li className="flex items-start gap-3 border-b p-2 text-sm last:border-b-0">
      <label className="flex w-32 shrink-0 items-center gap-2">
        <input
          id={id}
          type="checkbox"
          checked={isIncluded}
          aria-busy={isBusy || undefined}
          aria-disabled={lock.locked || undefined}
          aria-invalid={error ? true : undefined}
          aria-describedby={[lock["aria-describedby"], `${id}-says`].filter(Boolean).join(" ")}
          onChange={(e) => {
            if (isBusy || lock.locked) return;
            focusPressed(e.target);
            onChange(e.target.checked);
          }}
          className="accent-primary size-4 shrink-0 aria-disabled:opacity-50"
        />
        <span>{name}</span>
      </label>
      <div id={`${id}-says`} className="flex min-w-0 flex-1 items-start gap-3">
        <span className="w-36 shrink-0 tabular-nums">{t("import.workbook.months.count", { count: rowCount, n: n(rowCount) })}</span>
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          {existingCount > 0 && <p>{t("import.workbook.months.inUse", { count: existingCount, n: n(existingCount) })}</p>}
          {existingCount > 0 && isIncluded && <p className="text-muted-foreground text-xs">{t("import.workbook.months.duplicates")}</p>}
          {!month.agrees && sheetTotal && (
            <>
              <p className="text-warning flex items-start gap-2">
                <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
                <span>{t("import.workbook.months.differs")}</span>
              </p>
              <p className="text-muted-foreground text-xs">{t("import.workbook.months.differsDetail", { rows: month.rowsTotal.display, sheet: sheetTotal.display })}</p>
            </>
          )}
          {error && (
            <FieldError id={`${id}-error`} controlId={id}>
              {t(answerCopyKey(error))}
            </FieldError>
          )}
        </div>
      </div>
    </li>
  );
}
