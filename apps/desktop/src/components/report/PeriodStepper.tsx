import { useState, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useToday } from "@/lib/civilDay";
import { addMonths, addYears, monthOf, monthParts } from "@/lib/period";

export interface PeriodStepperProps {
  /** The shown month, `YYYY-MM`; year mode shows its year. */
  month: string;
  /** Called with the new month (stepped by a month, a year, or back to the current one). */
  onChange: (month: string) => void;
  /** "year" steps by a year keeping the month number (Presupuesto "Año"). */
  unit?: "month" | "year";
  /** NOT_IMPLEMENTED: the arrows are disabled and the label does nothing. */
  disabled?: boolean;
  /** The label button, for pages that move focus to the stepper. */
  labelRef?: Ref<HTMLButtonElement>;
}

/**
 * MASTER §5.4 period stepper: ‹ label ›. The label returns to the current period and is
 * `aria-disabled` (never `disabled`, which drops focus) while that period is shown. A polite
 * live region announces the new period after every step.
 */
export function PeriodStepper({ month, onChange, unit = "month", disabled, labelRef }: PeriodStepperProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const yearly = unit === "year";
  const labelIn = (inYears: boolean, ym: string) => (inYears ? String(monthParts(ym).year) : names.label(ym));
  const label = (ym: string) => labelIn(yearly, ym);
  const step = (n: number) => (yearly ? addYears(month, n) : addMonths(month, n));
  const now = monthOf(useToday());
  // Year mode keeps the shown month number when it returns to the current year.
  const current = yearly ? addYears(month, monthParts(now).year - monthParts(month).year) : now;
  const isCurrent = label(month) === label(now);
  /** The last step, read out in the language shown. */
  const [announced, setAnnounced] = useState<{ month: string; yearly: boolean } | null>(null);

  const go = (next: string) => {
    if (disabled || next === month) return;
    setAnnounced({ month: next, yearly });
    onChange(next);
  };

  return (
    <div className="flex items-center gap-1">
      <Button
        variant="ghost"
        size="icon"
        aria-label={t(yearly ? "period.previousYear" : "period.previousMonth")}
        disabled={disabled}
        onClick={() => go(step(-1))}
      >
        <ChevronLeft aria-hidden />
      </Button>
      <Button
        ref={labelRef}
        variant="ghost"
        className="min-w-36 justify-center text-sm font-medium"
        aria-label={t(isCurrent ? "period.current" : "period.goToCurrent", { shown: label(month), period: label(now) })}
        aria-disabled={isCurrent || disabled || undefined}
        onClick={() => !isCurrent && go(current)}
      >
        {label(month)}
      </Button>
      <Button
        variant="ghost"
        size="icon"
        aria-label={t(yearly ? "period.nextYear" : "period.nextMonth")}
        disabled={disabled}
        onClick={() => go(step(1))}
      >
        <ChevronRight aria-hidden />
      </Button>
      <span className="sr-only" aria-live="polite">
        {announced && labelIn(announced.yearly, announced.month)}
      </span>
    </div>
  );
}
