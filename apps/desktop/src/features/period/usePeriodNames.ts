import { useMemo } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { monthOf, monthParts } from "@/lib/period";

type MonthKey = `${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12}`;
type WeekdayKey = `${0 | 1 | 2 | 3 | 4 | 5 | 6}`;

/**
 * Month and day names from the i18n catalogue (MASTER §5.4): never hand-written formatting.
 */
export function usePeriodNames() {
  const { t } = useTranslation();
  // Stable while the language is: callers may list it as a dependency.
  return useMemo(() => periodNames(t), [t]);
}

function periodNames(t: TFunction) {
  const month = (ym: string) => String(monthParts(ym).month) as MonthKey;
  const year = (ym: string) => String(monthParts(ym).year);
  const names = {
    /** "Noviembre 2026" (stepper label). */
    label: (ym: string) => t("period.label", { month: t(`period.month.${month(ym)}`), year: year(ym) }),
    /** "noviembre 2026" (inside a sentence). */
    inText: (ym: string) =>
      t("period.inText", { month: t(`period.monthLower.${month(ym)}`), year: year(ym) }),
    /** "nov" (chart axis). */
    short: (ym: string) => t(`period.monthShort.${month(ym)}`),
    /** "nov 2026". */
    shortWithYear: (ym: string) =>
      t("period.shortWithYear", { month: t(`period.monthShort.${month(ym)}`), year: year(ym) }),
    /** "12 de noviembre". */
    day: (ym: string, d: number) =>
      t("period.dayOfMonth", { day: d, month: t(`period.monthLower.${month(ym)}`) }),
    /** "12 de noviembre" for a civil day `YYYY-MM-DD` (inside a sentence). */
    dayOfMonth: (day: string) =>
      t("period.dayOfMonth", { day: Number(day.slice(8)), month: t(`period.monthLower.${month(monthOf(day))}`) }),
    /** "12 de noviembre de 2026" for a civil day `YYYY-MM-DD` (inside a sentence). */
    dayInText: (day: string) =>
      t("period.dayInText", {
        day: Number(day.slice(8)),
        month: t(`period.monthLower.${month(monthOf(day))}`),
        year: year(monthOf(day)),
      }),
    /** "10 oct" for a civil day `YYYY-MM-DD` (lists: Recurrentes, Próximos). */
    dayShort: (day: string) =>
      t("period.dayShort", {
        day: Number(day.slice(8)),
        month: t(`period.monthShort.${month(monthOf(day))}`),
      }),
    /** "12 nov 2026" for a civil day `YYYY-MM-DD` (Tasas de cambio's table and labels). */
    dayShortYear: (day: string) =>
      t("period.dayShortYear", {
        day: Number(day.slice(8)),
        month: t(`period.monthShort.${month(monthOf(day))}`),
        year: year(monthOf(day)),
      }),
    /** "1 – 31 dic 2026", "26 oct – 25 nov 2026" or "28 dic 2026 – 27 ene 2027" (Importar). */
    range: (from: string, to: string) => {
      if (from === to) return names.dayShortYear(from);
      if (year(monthOf(from)) !== year(monthOf(to))) return t("period.range", { from: names.dayShortYear(from), to: names.dayShortYear(to) });
      const inYear = { year: year(monthOf(to)) };
      if (monthOf(from) !== monthOf(to)) return t("period.rangeInYear", { ...inYear, from: names.dayShort(from), to: names.dayShort(to) });
      return t("period.rangeInMonth", { ...inYear, from: Number(from.slice(8)), to: Number(to.slice(8)), month: names.short(monthOf(to)) });
    },
    /** "L" for a weekday 0–6 (Sunday first). */
    weekdayInitial: (weekday: number) => t(`period.weekdayInitial.${String(weekday) as WeekdayKey}`),
  };
  return names;
}
