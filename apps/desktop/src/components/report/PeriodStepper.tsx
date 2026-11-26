import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { addMonths, currentMonth } from "@/lib/period";

export interface PeriodStepperProps {
  /** The shown month, `YYYY-MM`. */
  month: string;
  onChange: (month: string) => void;
  disabled?: boolean;
}

/**
 * MASTER §5.4 period stepper (months): ‹ label ›. The label returns to the current month and
 * is `aria-disabled` (never `disabled`, which drops focus) while that month is shown. A
 * polite live region announces the new period after every step.
 */
export function PeriodStepper({ month, onChange, disabled }: PeriodStepperProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const current = currentMonth();
  const isCurrent = month === current;
  const [announcement, setAnnouncement] = useState("");

  const go = (next: string) => {
    if (disabled || next === month) return;
    setAnnouncement(names.label(next));
    onChange(next);
  };

  return (
    <div className="flex items-center gap-1">
      <Button
        variant="ghost"
        size="icon"
        aria-label={t("period.previousMonth")}
        disabled={disabled}
        onClick={() => go(addMonths(month, -1))}
      >
        <ChevronLeft aria-hidden />
      </Button>
      <Button
        variant="ghost"
        className="min-w-36 justify-center text-sm font-medium"
        aria-label={t("period.goToCurrent", { period: names.label(current) })}
        aria-disabled={isCurrent || disabled || undefined}
        onClick={() => !isCurrent && go(current)}
      >
        {names.label(month)}
      </Button>
      <Button
        variant="ghost"
        size="icon"
        aria-label={t("period.nextMonth")}
        disabled={disabled}
        onClick={() => go(addMonths(month, 1))}
      >
        <ChevronRight aria-hidden />
      </Button>
      <span className="sr-only" aria-live="polite">
        {announcement}
      </span>
    </div>
  );
}
