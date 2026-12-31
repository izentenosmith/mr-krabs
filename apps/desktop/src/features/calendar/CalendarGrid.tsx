import { useMemo, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import type { CalendarDto, CategoryKind, MoneyDto } from "@mr-krabs/api-client";

import { DrillDownLink } from "@/components/report/DrillDownLink";
import { ReportAmount, creditSuffix, isZero } from "@/components/report/ReportAmount";
import { ReportGrid, type ReportGridColumn, type ReportGridHandle } from "@/components/report/ReportGrid";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { dayOf, weekdayOf } from "@/lib/period";
import { cn } from "@/lib/utils";

/** What a quick-add opens the transaction dialog with, and the cell to return focus to. */
export interface QuickAddTarget {
  date: string;
  kind?: "expense" | "income";
  categoryId?: string;
  rowKey: string;
  columnId: string;
}

/** A calendar row as the grid's cells see it: a category, or one of the two day-total rows. */
interface CalendarRowData {
  days: MoneyDto[];
  /** A category row's month total; the day-total rows have none. */
  total: MoneyDto | null;
  /** Expense amounts: a negative one is a credit (budget.md credit rule). */
  expense: boolean;
}

export interface CalendarGridProps {
  calendar: CalendarDto;
  /** Today's civil date, for the current day's header. */
  today: string;
  onQuickAdd: (target: QuickAddTarget) => void;
  handleRef?: Ref<ReportGridHandle>;
  busy?: boolean;
}

/**
 * A quick-add button fills its cell: 36px less the cell's bottom border, so the row stays at 36px
 * (MASTER §4). Its plus shows at the top-left on hover and focus (calendar.md "Quick-add").
 */
const FILL_CELL = "group relative -mx-3 flex h-[calc(2.25rem-1px)] w-[calc(100%+1.5rem)] px-3";
const PLUS = "text-muted-foreground absolute top-1 left-1 size-3 opacity-0 group-hover:opacity-100";

const dayColumn = (d: number) => `d${d}`;

/** Whether every amount in the month is zero (calendar.md "No amounts"). */
export function hasNoAmounts(calendar: CalendarDto): boolean {
  const all = [
    ...calendar.rows.flatMap((r) => [...r.days, r.total]),
    ...calendar.dayTotals.expense,
    ...calendar.dayTotals.income,
  ];
  return all.every(isZero);
}

/**
 * calendar.md: categories × days of one month on the shared report grid. Day cells and day
 * headers quick-add; a row's Total and the day totals drill down. Presentational.
 */
export function CalendarGrid({ calendar, today, onQuickAdd, handleRef, busy }: CalendarGridProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const { month, daysInMonth } = calendar;

  const rows = useMemo(
    () =>
      calendar.rows.map((r) => ({
        category: r.category,
        data: { days: r.days, total: r.total, expense: r.category.kind === "expense" } as CalendarRowData,
      })),
    [calendar.rows],
  );
  const summaryRows = useMemo(
    () => [
      {
        key: "expense",
        label: t("calendar.expenseDay"),
        data: { days: calendar.dayTotals.expense, total: null, expense: true } as CalendarRowData,
        stickyBottom: true,
      },
      {
        key: "income",
        label: t("calendar.incomeDay"),
        data: { days: calendar.dayTotals.income, total: null, expense: false } as CalendarRowData,
        stickyBottom: true,
      },
    ],
    [calendar.dayTotals, t],
  );

  const columns = useMemo<ReportGridColumn<CalendarRowData>[]>(() => {
    const days = Array.from({ length: daysInMonth }, (_, i) => i + 1).map(
      (d): ReportGridColumn<CalendarRowData> => {
        const date = dayOf(month, d);
        const dayName = names.dateInText(date);
        const columnId = dayColumn(d);
        return {
          id: columnId,
          headerLabel: dayName,
          current: date === today,
          headerFocusable: true,
          minWidth: 80,
          align: "end",
          header: (
            <button
              type="button"
              tabIndex={-1}
              aria-label={t("calendar.addDay", { day: dayName })}
              onClick={() => onQuickAdd({ date, rowKey: "header", columnId })}
              className={cn(FILL_CELL, "flex-col items-end justify-center")}
            >
              <Plus aria-hidden className={cn(PLUS, "[th:focus-visible_&]:opacity-100")} />
              <span className="text-foreground text-xs font-medium">{d}</span>
              <span className="text-muted-foreground text-xs">{names.weekdayInitial(weekdayOf(month, d))}</span>
            </button>
          ),
          cell: (row) => {
            const money = row.data.days[d - 1];
            if (!money) return null;
            if (row.type === "summary") {
              // Day totals: blank when zero (never sums in the UI); else a drill-down.
              if (isZero(money)) return null;
              return (
                <DrillDownLink
                  search={{ day: date }}
                  label={t("calendar.dayLink", {
                    amount: `${money.display}${creditSuffix(money, row.data.expense, t)}`,
                    day: dayName,
                  })}
                >
                  <ReportAmount money={money} expense={row.data.expense} />
                </DrillDownLink>
              );
            }
            const { category } = row;
            const kind = category.kind as Extract<CategoryKind, "expense" | "income">;
            const label = isZero(money)
              ? t("calendar.addEmpty", { day: dayName, category: category.name })
              : t("calendar.addCell", {
                  amount: `${money.display}${creditSuffix(money, row.data.expense, t)}`,
                  day: dayName,
                  category: category.name,
                });
            return (
              <button
                type="button"
                tabIndex={-1}
                aria-label={label}
                // An archived category has left every picker: its row passes the date and kind only.
                onClick={() =>
                  onQuickAdd({
                    date,
                    kind,
                    categoryId: category.isArchived ? undefined : category.id,
                    rowKey: row.key,
                    columnId,
                  })
                }
                className={cn(FILL_CELL, "items-center justify-end")}
              >
                <Plus aria-hidden className={cn(PLUS, "[td:focus-visible_&]:opacity-100")} />
                {!isZero(money) && <ReportAmount money={money} expense={row.data.expense} />}
              </button>
            );
          },
        };
      },
    );
    const total: ReportGridColumn<CalendarRowData> = {
      id: "total",
      header: t("calendar.total"),
      minWidth: 120,
      align: "end",
      sticky: "end",
      cell: (row) => {
        const money = row.data.total;
        if (row.type !== "category" || !money) return null;
        return (
          <DrillDownLink
            search={{ categoryId: row.category.id, month }}
            label={t("calendar.totalLink", {
              amount: `${money.display}${creditSuffix(money, row.data.expense, t)}`,
              category: row.category.name,
              month: names.inText(month),
            })}
          >
            <ReportAmount money={money} expense={row.data.expense} />
          </DrillDownLink>
        );
      },
    };
    return [...days, total];
  }, [month, daysInMonth, today, onQuickAdd, t, names]);

  return (
    <ReportGrid
      label={t("calendar.gridLabel", { month: names.inText(month) })}
      firstColumnHeader={t("calendar.category")}
      firstColumnWidth={200}
      columns={columns}
      rows={rows}
      summaryRows={summaryRows}
      handleRef={handleRef}
      busy={busy}
      startAtCurrent
    />
  );
}
