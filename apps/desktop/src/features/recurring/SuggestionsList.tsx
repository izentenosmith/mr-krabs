import { useTranslation } from "react-i18next";
import type { RecurringSuggestionDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { CUT_ROW, CutText } from "@/components/CutText";
import { LockedButton } from "@/components/LockedButton";

import { useRecurringText } from "./text";

export interface SuggestionsListProps {
  suggestions: RecurringSuggestionDto[];
  onCreate: (s: RecurringSuggestionDto, opener: HTMLElement) => void;
  onDismiss: (s: RecurringSuggestionDto, button: HTMLElement) => void;
  /** The suggestion whose Descartar is in flight (R4). */
  dismissing?: string | null;
}

/** pages/recurring.md "Sugerencias": rows of 56px. Presentational. */
export function SuggestionsList({ suggestions, onCreate, onDismiss, dismissing }: SuggestionsListProps) {
  const { t } = useTranslation();
  const text = useRecurringText();
  return (
    <ul className="flex flex-col">
      {suggestions.map((s) => {
        const accounts =
          s.kind === "transfer"
            ? t("recurring.transferAccounts", { from: s.accountName, to: s.toAccountName ?? "" })
            : t("recurring.accountCategory", { account: s.accountName, category: s.categoryName ?? "" });
        const freq = text.frequency(s.recurrence, s.startDate);
        return (
          <li key={s.key} {...CUT_ROW} data-suggestion={s.key} className="flex min-h-14 items-center gap-3 border-b py-1.5 last:border-b-0">
            {/* The description keeps 9rem (MASTER §5.1): the frequency gives way, on two lines. */}
            <div className="min-w-36 flex-1">
              <p className="text-sm font-medium">
                <CutText className="block">{s.description}</CutText>
              </p>
              <p className="text-muted-foreground text-xs">
                <CutText className="block">{accounts}</CutText>
              </p>
            </div>
            <div className="min-w-0 text-[13px]">
              <CutText lines={2} explanation={s.windowDays > 0 ? t("recurring.freq.windowTitle", { count: s.windowDays }) : undefined}>
                {freq}
                {s.windowDays > 0 && t("recurring.freq.window", { n: s.windowDays })}
              </CutText>
            </div>
            <div className="text-[13px] whitespace-nowrap tabular-nums">{text.amount(s.amount)}</div>
            <div className="text-muted-foreground text-xs whitespace-nowrap">
              {t("recurring.suggestions.count", { count: s.count })}
            </div>
            <div className="flex shrink-0 gap-1">
              <Button data-create size="sm" variant="outline" aria-label={t("recurring.suggestions.createName", { description: s.description })} onClick={(e) => onCreate(s, e.currentTarget)}>
                {t("recurring.suggestions.create")}
              </Button>
              <LockedButton
                size="sm"
                variant="ghost"
                locked={dismissing === s.key}
                aria-busy={dismissing === s.key || undefined}
                aria-label={t("recurring.suggestions.dismissName", { description: s.description })}
                onClick={(e) => onDismiss(s, e.currentTarget)}
              >
                {t("recurring.suggestions.dismiss")}
              </LockedButton>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
