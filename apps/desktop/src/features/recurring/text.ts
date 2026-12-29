import { useMemo } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type {
  AmountExpectationDto,
  RecurrenceDto,
  RecurringKind,
  RecurringTemplateDto,
} from "@mr-krabs/api-client";

import { percentText } from "@/lib/percent";

type MonthKey = `${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12}`;

/** pages/recurring.md "Amount text": every amount is Rust's `display` placed in a template. */
export function amountText(t: TFunction, language: string, e: AmountExpectationDto | null): string {
  if (!e) return t("recurring.rules.none");
  switch (e.mode) {
    case "exact":
      return e.amount.display;
    case "approximate":
      return t("recurring.amount.approx", { amount: e.amount.display, tolerance: percentText(e.tolerance, language) });
    case "range":
      return t("recurring.amount.range", { min: e.min.display, max: e.max.display });
  }
}

/** "{cuenta} · {categoría}", or "{desde} → {hacia}" for a transfer (DEC-108). */
export function accountText(t: TFunction, template: RecurringTemplateDto): string {
  return template.type === "transfer"
    ? t("recurring.transferAccounts", { from: template.fromAccountName, to: template.toAccountName })
    : t("recurring.accountCategory", { account: template.accountName, category: template.categoryName });
}

/**
 * Frequency text from the rule's structured fields, never from the `rrule` string
 * (pages/recurring.md). A yearly rule repeats in `anchor`'s month (its next date).
 */
export function frequencyText(t: TFunction, r: RecurrenceDto, anchor: string): string {
  const n = r.interval;
  const one = n === 1;
  if (r.freq === "weekly") return one ? t("recurring.freq.weekly") : t("recurring.freq.everyWeeks", { n });
  const last = r.monthDay === -1;
  const d = r.monthDay ?? Number(anchor.slice(8));
  if (r.freq === "monthly") {
    if (last) return one ? t("recurring.freq.monthlyLast") : t("recurring.freq.everyMonthsLast", { n });
    return one ? t("recurring.freq.monthlyDay", { d }) : t("recurring.freq.everyMonthsDay", { n, d });
  }
  const month = t(`period.monthLower.${String(Number(anchor.slice(5, 7))) as MonthKey}`);
  if (last) return one ? t("recurring.freq.yearlyLast", { month }) : t("recurring.freq.everyYearsLast", { n, month });
  return one ? t("recurring.freq.yearlyDay", { d, month }) : t("recurring.freq.everyYearsDay", { n, d, month });
}

export function kindText(t: TFunction, kind: RecurringKind) {
  return t(`recurring.kind.${kind}`);
}

/** The page's text helpers, stable while the language is. */
export function useRecurringText() {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  return useMemo(
    () => ({
      amount: (e: AmountExpectationDto | null) => amountText(t, language, e),
      accounts: (template: RecurringTemplateDto) => accountText(t, template),
      frequency: (r: RecurrenceDto, anchor: string) => frequencyText(t, r, anchor),
      kind: (k: RecurringKind) => kindText(t, k),
    }),
    [t, language],
  );
}
