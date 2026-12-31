import { useCallback, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api, type NewTxInput, type View } from "@mr-krabs/api-client";

import { useLens } from "@/features/lens/lens";

import { LoadError } from "@/components/LoadError";
import { GridPage } from "@/components/treegrid/GridRegion";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import type { ReportGridHandle } from "@/components/report/ReportGrid";
import { useShownMonth } from "@/features/period/usePeriod";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { refreshAfterTxWrite } from "@/features/transactions/refresh";
import { TxDialog } from "@/features/transactions/TxDialog";
import { useTxDialogData } from "@/features/transactions/useTxDialogData";
import { isNotImplemented } from "@/lib/api-errors";
import { useToday } from "@/lib/civilDay";

import { CalendarGrid, hasNoAmounts, type QuickAddTarget } from "./CalendarGrid";

export const calendarKey = (month: string, view: View) => ["report", "calendar", { month, view }] as const;

/** calendar.md: the month's day grid with quick-add (REQ-29). */
export function CalendarPage() {
  const { t } = useTranslation();
  const view = useLens();
  const names = usePeriodNames();
  const queryClient = useQueryClient();
  const [month, setMonth] = useShownMonth();
  const calendar = useQuery({
    queryKey: calendarKey(month, view),
    queryFn: () => api.report.monthCalendar({ month, view }),
  });
  const today = useToday();
  const dialogData = useTxDialogData(view);
  const grid = useRef<ReportGridHandle>(null);
  // One quick-add at a time; `key` identifies the opening.
  const [quickAdd, setQuickAdd] = useState<(QuickAddTarget & { key: number }) | null>(null);
  const opened = useRef(0);
  const notAvailable = calendar.isError && isNotImplemented(calendar.error);
  // A quick-add opens once the trees have answered, so its preset sees the real lists (X-13
  // F2). Once shown it stays, with what was typed, while a failed tree is fetched again and is
  // pending once more (F32, DEC-64).
  const [shownKey, setShownKey] = useState<number | null>(null);
  if (quickAdd && dialogData.treesSettled && shownKey !== quickAdd.key) setShownKey(quickAdd.key);
  const dialogShown = quickAdd !== null && (dialogData.treesSettled || shownKey === quickAdd.key);

  const openQuickAdd = useCallback((target: QuickAddTarget) => {
    setQuickAdd({ ...target, key: ++opened.current });
  }, []);

  /** Closes the dialog and returns focus to the cell that opened it (calendar.md). */
  const close = (target: QuickAddTarget) => {
    setQuickAdd(null);
    requestAnimationFrame(() => grid.current?.focusCell(target.rowKey, target.columnId));
  };

  const save = async (target: QuickAddTarget, input: NewTxInput) => {
    await api.tx.create(input); // a failure stays in the dialog (TxDialog maps it)
    close(target);
    void refreshAfterTxWrite(queryClient);
  };

  return (
    <GridPage lensRegion>
      <header className="flex h-11 items-center gap-3">
        <PageTitle>{t("calendar.title")}</PageTitle>
        <div className="ml-auto">
          <PeriodStepper month={month} onChange={setMonth} disabled={notAvailable && !calendar.data} />
        </div>
      </header>
      {/* The transaction dialog's accounts and category trees: one alert and retry when they fail (F2). */}
      {dialogData.supportFailure && (
        <LoadError focusTitle
          error={dialogData.supportFailure.error}
          onRetry={() => dialogData.support.forEach((q) => q.isError && void q.refetch())}
        />
      )}
      {/* A failed refetch keeps the month on screen (F4) and says so, with Reintentar (F49). */}
      {calendar.isError && !notAvailable && (
        <LoadError focusTitle error={calendar.error} onRetry={() => void calendar.refetch()} />
      )}
      {calendar.data ? (
        <>
          <ExcludedNotice report={calendar.data} period={names.inText(month)} />
          {hasNoAmounts(calendar.data) && calendar.data.excluded.length === 0 && (
            <p className="text-muted-foreground text-sm">{t("calendar.noAmounts", { month: names.inText(month) })}</p>
          )}
          <CalendarGrid
            // Another month or lens is another grid, also when its data is already here.
            key={`${month} ${view}`}
            calendar={calendar.data}
            today={today}
            onQuickAdd={openQuickAdd}
            handleRef={grid}
            busy={calendar.isFetching}
          />
        </>
      ) : notAvailable ? (
        <NotAvailable className="justify-center rounded-lg border p-8" />
      ) : calendar.isError ? null : (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      )}
      {quickAdd && dialogShown && (
        <TxDialog
          open
          key={quickAdd.key}
          mode="create"
          preset={{ date: quickAdd.date, kind: quickAdd.kind, categoryId: quickAdd.categoryId }}
          accounts={dialogData.accountOptions}
          categories={dialogData.categories}
          budgetMode={dialogData.budgetMode}
          household={dialogData.household}
          onOpenChange={(isOpen) => !isOpen && close(quickAdd)}
          onSubmit={(input) => save(quickAdd, input)}
        />
      )}
    </GridPage>
  );
}
