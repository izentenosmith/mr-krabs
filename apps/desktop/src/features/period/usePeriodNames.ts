import { useMemo } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { useToday } from "@/lib/civilDay";
import { monthOf, monthParts } from "@/lib/period";

type MonthKey = `${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12}`;
type WeekdayKey = `${0 | 1 | 2 | 3 | 4 | 5 | 6}`;

/**
 * Month and day names from the i18n catalogue (MASTER §5.4): never hand-written formatting.
 * The numeric parts (day, year) come from `Intl` in the active language (DEC-927).
 *
 * A date is `date` or `dateInText`: both write the year only when it is not today's (MASTER §9).
 * `dayShortYear`, `dayInText` and `range` always write it: Tasas de cambio, Importar, and what names a period.
 */
export function usePeriodNames() {
  const { t, i18n } = useTranslation();
  const lng = i18n.language;
  const thisYear = useToday().slice(0, 4);
  // Stable while the language and the year are: callers may list it as a dependency.
  return useMemo(() => periodNames(t, lng, thisYear), [t, lng, thisYear]);
}

function periodNames(t: TFunction, lng: string, thisYear: string) {
  const dayFormat = new Intl.DateTimeFormat(lng, { day: "numeric", timeZone: "UTC" });
  const yearFormat = new Intl.DateTimeFormat(lng, { year: "numeric", timeZone: "UTC" });
  const month = (ym: string) => String(monthParts(ym).month) as MonthKey;
  // `Date.UTC` reads years 0–99 as 1900–1999.
  const year = (ym: string) => yearFormat.format(new Date(0).setUTCFullYear(monthParts(ym).year));
  const dayNumber = (d: number) => dayFormat.format(Date.UTC(2000, 0, d));
  const isThisYear = (day: string) => day.slice(0, 4) === thisYear;
  const dayShort = (day: string) =>
    t("period.dayShort", { day: dayNumber(Number(day.slice(8))), month: t(`period.monthShort.${month(monthOf(day))}`) });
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
    /** "10 oct", or "10 oct 2025" in another year, for a civil day `YYYY-MM-DD` (lists, cards, labels). */
    date: (day: string): string => (isThisYear(day) ? dayShort(day) : names.dayShortYear(day)),
    /** "12 de noviembre", or "12 de noviembre de 2025" in another year (inside a sentence). */
    dateInText: (day: string): string =>
      isThisYear(day)
        ? t("period.dayOfMonth", { day: dayNumber(Number(day.slice(8))), month: t(`period.monthLower.${month(monthOf(day))}`) })
        : names.dayInText(day),
    /** "12 de noviembre de 2026" for a civil day `YYYY-MM-DD` (a filter's day). */
    dayInText: (day: string) =>
      t("period.dayInText", {
        day: dayNumber(Number(day.slice(8))),
        month: t(`period.monthLower.${month(monthOf(day))}`),
        year: year(monthOf(day)),
      }),
    /** "12 nov 2026" for a civil day `YYYY-MM-DD` (Tasas de cambio, Importar). */
    dayShortYear: (day: string) =>
      t("period.dayShortYear", {
        day: dayNumber(Number(day.slice(8))),
        month: t(`period.monthShort.${month(monthOf(day))}`),
        year: year(monthOf(day)),
      }),
    /** "1 – 31 dic 2026", "26 oct – 25 nov 2026" or "28 dic 2026 – 27 ene 2027". */
    range: (from: string, to: string) => {
      if (from === to) return names.dayShortYear(from);
      if (year(monthOf(from)) !== year(monthOf(to))) return t("period.range", { from: names.dayShortYear(from), to: names.dayShortYear(to) });
      const inYear = { year: year(monthOf(to)) };
      if (monthOf(from) !== monthOf(to)) return t("period.rangeInYear", { ...inYear, from: dayShort(from), to: dayShort(to) });
      return t("period.rangeInMonth", { ...inYear, from: dayNumber(Number(from.slice(8))), to: dayNumber(Number(to.slice(8))), month: names.short(monthOf(to)) });
    },
    /** "L" for a weekday 0–6 (Sunday first). */
    weekdayInitial: (weekday: number) => t(`period.weekdayInitial.${String(weekday) as WeekdayKey}`),
  };
  return names;
}
