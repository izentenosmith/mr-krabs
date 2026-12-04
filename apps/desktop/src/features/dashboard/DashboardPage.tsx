import { useEffect, useRef, useState, type ReactNode } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Inbox } from "lucide-react";
import { api, type BreakdownDto, type CashFlowDto, type View } from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import { isZero } from "@/components/report/ReportAmount";
import { Button } from "@/components/ui/button";
import { useShownMonth } from "@/features/period/usePeriod";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { isNotImplemented } from "@/lib/api-errors";
import { monthWindow } from "@/lib/period";

import { CashFlowChart } from "./CashFlowChart";
import { SpendingByGroup } from "./SpendingByGroup";
import { StatTiles } from "./StatTiles";

// M2 reads the combined view (budget.md "View and scope"); the lens switcher is M3's.
const VIEW: View = "combined";


/** dashboard.md "No amounts": every amount zero and no excluded currency. */
function cashFlowIsEmpty(c: CashFlowDto) {
  return (
    c.excluded.length === 0 &&
    c.months.every((m) => [m.income, m.expense, m.saved, m.freeCashFlow].every(isZero))
  );
}
function spendingIsEmpty(s: BreakdownDto) {
  return s.excluded.length === 0 && isZero(s.total) && s.rows.every((r) => isZero(r.amount));
}

/** A dashboard section: a bordered card without shadow (MASTER §4). */
function Section({ children, busy }: { children: ReactNode; busy?: boolean }) {
  return (
    <section aria-busy={busy || undefined} className="bg-card flex flex-col gap-3 rounded-lg border p-4">
      {children}
    </section>
  );
}

function Empty() {
  const { t } = useTranslation();
  return (
    <div className="text-muted-foreground flex flex-col items-center gap-2 py-6 text-center">
      <Inbox aria-hidden className="size-6" />
      <p className="text-sm">{t("dashboard.empty")}</p>
      <Button asChild variant="outline" size="sm">
        <Link to="/transactions">{t("dashboard.goToTransactions")}</Link>
      </Button>
    </div>
  );
}

function Loading() {
  const { t } = useTranslation();
  return (
    <p aria-busy className="text-muted-foreground text-sm">
      {t("shell.loading")}
    </p>
  );
}

/** dashboard.md: Resumen — stat tiles, the 12-month cash flow and spending by group (REQ-30). */
export function DashboardPage() {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const [month, setMonth] = useShownMonth();
  // Enter in the chart keeps the previous window on screen while the new one loads.
  const [fromChart, setFromChart] = useState(false);
  const window12 = monthWindow(month);
  const cashFlow = useQuery({
    queryKey: ["report", "cashFlow", { ...window12, view: VIEW }],
    queryFn: () => api.report.cashFlow({ ...window12, view: VIEW }),
    placeholderData: fromChart ? keepPreviousData : undefined,
  });
  const spending = useQuery({
    queryKey: ["report", "spending", { from: month, to: month, view: VIEW }],
    queryFn: () => api.report.spending({ from: month, to: month, view: VIEW }),
  });
  const retry = useRef<HTMLButtonElement>(null);
  const stepperLabel = useRef<HTMLButtonElement>(null);
  const cashFlowNotAvailable = cashFlow.isError && isNotImplemented(cashFlow.error);

  // After Enter: once the new window answers, the stepper's normal loading returns. When the plot
  // is replaced, focus moves off it: to Reintentar on an error, else to the stepper (not
  // available, or a window with no amounts, F20).
  const windowEmpty = !!cashFlow.data && cashFlowIsEmpty(cashFlow.data);
  useEffect(() => {
    if (!fromChart || cashFlow.isPlaceholderData || cashFlow.isFetching) return;
    setFromChart(false);
    if (cashFlow.isError && !cashFlowNotAvailable) retry.current?.focus();
    else if (cashFlow.isError || windowEmpty) stepperLabel.current?.focus();
  }, [fromChart, cashFlow.isPlaceholderData, cashFlow.isFetching, cashFlow.isError, cashFlowNotAvailable, windowEmpty]);

  const shown = cashFlow.data?.months.find((m) => m.month === month) ?? cashFlow.data?.months.at(-1);
  const windowText = t("period.range", {
    from: names.shortWithYear(window12.from),
    to: names.shortWithYear(window12.to),
  });
  // Data first: a failed background refetch keeps what is on screen (F4).
  const cashFlowFailed = cashFlow.isError && !cashFlow.data;
  const chartShown = !!cashFlow.data && !cashFlowIsEmpty(cashFlow.data);
  const cashFlowHeading = (
    <h3 className="text-base font-semibold">
      {t("dashboard.cashFlow")}
      <span className="text-muted-foreground ml-2 text-sm font-normal">{windowText}</span>
    </h3>
  );

  return (
    <section className="flex flex-col gap-6">
      <header className="flex h-11 items-center gap-3">
        <h2 className="text-xl font-semibold">{t("dashboard.title")}</h2>
        <div className="ml-auto">
          <PeriodStepper month={month} onChange={setMonth} labelRef={stepperLabel} />
        </div>
      </header>

      {/* The tiles follow the cash-flow card's state (dashboard.md). */}
      {shown ? (
        <StatTiles month={shown} busy={cashFlow.isPlaceholderData} />
      ) : cashFlowNotAvailable ? (
        <NotAvailable className="rounded-lg border p-4" />
      ) : cashFlow.isPending ? (
        <Loading />
      ) : null}

      <Section busy={cashFlow.isFetching && !cashFlow.isPending}>
        {/* The chart draws the heading beside its view toggle; every other state shows it alone. */}
        {!chartShown && cashFlowHeading}
        {cashFlow.data ? (
          chartShown ? (
            <CashFlowChart
              heading={cashFlowHeading}
              notice={<ExcludedNotice excluded={cashFlow.data.excluded} period={windowText} />}
              months={cashFlow.data.months}
              shownMonth={month}
              onShowMonth={(m) => {
                setFromChart(true);
                setMonth(m);
              }}
            />
          ) : (
            <>
              <ExcludedNotice excluded={cashFlow.data.excluded} period={windowText} />
              <Empty />
            </>
          )
        ) : cashFlowNotAvailable ? (
          <NotAvailable />
        ) : cashFlowFailed ? (
          <LoadError error={cashFlow.error} onRetry={() => void cashFlow.refetch()} retryRef={retry} />
        ) : (
          <Loading />
        )}
      </Section>

      <Section busy={spending.isFetching && !spending.isPending}>
        <h3 className="text-base font-semibold">
          {t("dashboard.spending")}
          <span className="text-muted-foreground ml-2 text-sm font-normal">{names.inText(month)}</span>
        </h3>
        {spending.data ? (
          <>
            <ExcludedNotice excluded={spending.data.excluded} period={names.inText(month)} />
            {spendingIsEmpty(spending.data) ? <Empty /> : <SpendingByGroup spending={spending.data} month={month} />}
          </>
        ) : spending.isError && isNotImplemented(spending.error) ? (
          <NotAvailable />
        ) : spending.isError ? (
          <LoadError error={spending.error} onRetry={() => void spending.refetch()} />
        ) : (
          <Loading />
        )}
      </Section>
    </section>
  );
}
