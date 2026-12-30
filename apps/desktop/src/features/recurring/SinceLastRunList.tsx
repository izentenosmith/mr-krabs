import { useImperativeHandle, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { Clock } from "lucide-react";
import type { OccurrenceDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { CUT_ROW, CutText } from "@/components/CutText";
import { usePeriodNames } from "@/features/period/usePeriodNames";

import { occurrenceId } from "./queries";
import { useRecurringText } from "./text";
import { useWindowRows } from "@/lib/windowRows";

export interface SinceLastRunListProps {
  /** Brings the occurrence at this index into the window (past 50 rows only some render). */
  reveal?: Ref<(index: number) => boolean>;
  occurrences: OccurrenceDto[];
  /** Line 2 of a row: the rule's account text, when the page has the rule (Q-ui-recurring-4). */
  accountsText: (ruleId: string) => string | undefined;
  onPost: (o: OccurrenceDto, opener: HTMLElement) => void;
  onSkip: (o: OccurrenceDto, opener: HTMLElement) => void;
}

/** Since-last-run rows are two-line, 52px (pages/recurring.md). */
const ROW_HEIGHT = 52;

/** pages/recurring.md "Desde la última vez": two-line rows, oldest first. Presentational. */
export function SinceLastRunList({ occurrences, accountsText, onPost, onSkip, reveal }: SinceLastRunListProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const text = useRecurringText();
  const rows = useWindowRows<HTMLUListElement>(occurrences.length, ROW_HEIGHT);
  useImperativeHandle(reveal, () => rows.scrollToIndex, [rows.scrollToIndex]);
  return (
    <ul ref={rows.ref} className="flex flex-col">
      {rows.padTop > 0 && <li aria-hidden style={{ height: rows.padTop }} />}
      {rows.indices.map((index) => {
        const o = occurrences[index]!;
        const sub = accountsText(o.ruleId);
        const about = { name: o.ruleName, date: names.dayShort(o.date) };
        return (
          <li
            key={occurrenceId(o)}
            {...CUT_ROW}
            data-occurrence-index={index}
            aria-setsize={occurrences.length}
            aria-posinset={index + 1}
            className="flex min-h-[52px] items-center gap-3 border-b py-1.5 text-[13px] last:border-b-0"
          >
            <div className="min-w-0 flex-1">
              <p className="flex items-center gap-2">
                {o.overdue && (
                  <span className="text-warning inline-flex items-center gap-1">
                    <Clock aria-hidden className="size-3.5" />
                    {t("recurring.overdue")}
                  </span>
                )}
                <span className="whitespace-nowrap">{names.dayShort(o.date)}</span>
                <CutText className="font-medium">
                  {t("recurring.nameAndKind", { name: o.ruleName, kind: text.kind(o.kind) })}
                </CutText>
                <span className="ml-auto pl-3 whitespace-nowrap tabular-nums">{text.amount(o.expected)}</span>
              </p>
              {sub && (
                <p className="text-muted-foreground text-xs">
                  <CutText className="block">{sub}</CutText>
                </p>
              )}
            </div>
            <div className="flex w-44 shrink-0 justify-end gap-1">
              {o.actionable ? (
                <>
                  <Button data-post size="sm" variant="outline" aria-label={t("recurring.postName", about)} onClick={(e) => onPost(o, e.currentTarget)}>
                    {t("recurring.post")}
                  </Button>
                  <Button size="sm" variant="ghost" aria-label={t("recurring.skipName", about)} onClick={(e) => onSkip(o, e.currentTarget)}>
                    {t("recurring.skip")}
                  </Button>
                </>
              ) : (
                <p className="text-muted-foreground text-right text-xs">
                  {t("recurring.oldestFirst", { date: names.dayShort(o.ruleNextDate) })}
                </p>
              )}
            </div>
          </li>
        );
      })}
      {rows.padBottom > 0 && <li aria-hidden style={{ height: rows.padBottom }} />}
    </ul>
  );
}
