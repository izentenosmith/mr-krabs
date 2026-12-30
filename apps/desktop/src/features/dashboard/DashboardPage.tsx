import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Inbox } from "lucide-react";
import { api, type BreakdownDto, type CashFlowDto, type MemberDto } from "@mr-krabs/api-client";

import { keepPreviousInLens, useLens } from "@/features/lens/lens";

import { MemberOptions } from "@/components/form/MemberOptions";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import { isZero } from "@/components/report/ReportAmount";
import { Button } from "@/components/ui/button";
import { useShownMonth } from "@/features/period/usePeriod";
import { useBootstrap } from "@/features/shell/bootstrap";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { isNotImplemented } from "@/lib/api-errors";
import { monthWindow } from "@/lib/period";
import { cn } from "@/lib/utils";

import { CashFlowChart } from "./CashFlowChart";
import { SpendingByGroup } from "./SpendingByGroup";
import { StatTiles } from "./StatTiles";
import { UpcomingCard } from "./UpcomingCard";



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

function Empty({ member }: { member?: MemberDto }) {
  const { t } = useTranslation();
  return (
    <div className="text-muted-foreground flex flex-col items-center gap-2 py-6 text-center">
      <Inbox aria-hidden className="size-6" />
      <p className="text-sm">
        {member ? t("dashboard.emptyBy", { member: member.displayName }) : t("dashboard.empty")}
      </p>
      <Button asChild variant="outline" size="sm">
        <Link to="/transactions" search={member ? { memberId: member.id } : {}}>
          {t("dashboard.goToTransactions")}
        </Link>
      </Button>
    </div>
  );
}

/** Read between a card's title and its period, so they aren't one word; the eye gets a gap. */
const Separation = () => <span className="sr-only"> · </span>;

function Loading({ className }: { className?: string }) {
  const { t } = useTranslation();
  return (
    <p aria-busy className={cn("text-muted-foreground text-sm", className)}>
      {t("shell.loading")}
    </p>
  );
}

/** dashboard.md: Resumen — stat tiles, the 12-month cash flow and spending by group (REQ-30). */
export function DashboardPage() {
  const { t } = useTranslation();
  const view = useLens();
  const names = usePeriodNames();
  const [month, setMonth] = useShownMonth();
  // Enter in the chart keeps the previous window on screen while the new one loads.
  const [fromChart, setFromChart] = useState(false);
  const window12 = monthWindow(month);
  const cashFlow = useQuery({
    queryKey: ["report", "cashFlow", { ...window12, view }],
    queryFn: () => api.report.cashFlow({ ...window12, view }),
    placeholderData: fromChart ? keepPreviousInLens(view) : undefined,
  });
  // The spending card's member filter (dashboard.md "Member filter", DEC-201 Q6): its own
  // state, not URL state; with fewer than two members it is not offered and asks for everyone.
  const boot = useBootstrap({ refetchOnMount: false });
  const members = boot.data?.members ?? [];
  const [memberId, setMemberId] = useState<string>();
  const member = members.length > 1 ? members.find((m) => m.id === memberId) : undefined;
  const spendingQuery = { from: month, to: month, view, ...(member ? { memberId: member.id } : {}) };
  const spending = useQuery({
    queryKey: ["report", "spending", spendingQuery],
    queryFn: () => api.report.spending(spendingQuery),
    // A member change keeps the plot, aria-busy, until its answer (R9 b); a month or lens change doesn't.
    placeholderData: (previous, query) => {
      const asked = query?.queryKey[2] as { from?: string; view?: string } | undefined;
      return asked?.from === month && asked.view === view ? previous : undefined;
    },
  });
  // The member whose answer is on screen: while a member change is asked, the kept plot is the
  // previous member's, and its caption, links and empty copy say so.
  const answered = useRef(member);
  if (spending.data && !spending.isPlaceholderData) answered.current = member;
  const shownMember = spending.isPlaceholderData ? answered.current : member;
  const retry = useRef<HTMLButtonElement>(null);
  const stepperLabel = useRef<HTMLButtonElement>(null);
  const cashFlowNotAvailable = cashFlow.isError && isNotImplemented(cashFlow.error);

  const windowEmpty = !!cashFlow.data && cashFlowIsEmpty(cashFlow.data);
  const chartShown = !!cashFlow.data && !windowEmpty;
  // After Enter: once the new window answers, the stepper's normal loading returns. Focus moves
  // off the plot only when the plot is replaced (F59): to Reintentar on an error, else to the
  // stepper (not available, or a window with no amounts, F20).
  useEffect(() => {
    if (!fromChart || cashFlow.isPlaceholderData || cashFlow.isFetching) return;
    setFromChart(false);
    if (chartShown) return;
    if (cashFlow.isError && !cashFlowNotAvailable) retry.current?.focus();
    else if (cashFlow.isError || windowEmpty) stepperLabel.current?.focus();
  }, [fromChart, cashFlow.isPlaceholderData, cashFlow.isFetching, cashFlow.isError, cashFlowNotAvailable, windowEmpty, chartShown]);

  const shown = cashFlow.data?.months.find((m) => m.month === month) ?? cashFlow.data?.months.at(-1);
  const windowText = t("period.range", {
    from: names.shortWithYear(window12.from),
    to: names.shortWithYear(window12.to),
  });
  // Data first: a failed refetch keeps what is on screen (F4) and says so above it (F49).
  const cashFlowAlert =
    cashFlow.isError && !cashFlowNotAvailable ? (
      <LoadError error={cashFlow.error} onRetry={() => void cashFlow.refetch()} retryRef={retry} />
    ) : null;
  const spendingNotAvailable = spending.isError && isNotImplemented(spending.error);
  const cashFlowHeading = (
    <h2 className="text-base font-semibold">
      {t("dashboard.cashFlow")}
      <Separation />
      <span className="text-muted-foreground ml-2 text-sm font-normal">{windowText}</span>
    </h2>
  );

  return (
    <section data-lens-region className="flex flex-col gap-6">
      <header className="flex h-11 items-center gap-3">
        <PageTitle>{t("dashboard.title")}</PageTitle>
        <div className="ml-auto">
          <PeriodStepper
            month={month}
            onChange={(m) => {
              setFromChart(false); // a stepper change loads as usual; focus is not in the plot
              setMonth(m);
            }}
            labelRef={stepperLabel}
          />
        </div>
      </header>

      {/* The tiles follow the cash-flow card's state (dashboard.md). */}
      {shown ? (
        <StatTiles month={shown} busy={cashFlow.isPlaceholderData} />
      ) : cashFlowNotAvailable ? (
        <NotAvailable className="bg-card rounded-lg border p-4" />
      ) : cashFlow.isPending ? (
        <Loading className="bg-card rounded-lg border p-4" />
      ) : null}

      {/* M4 "Próximos": after the tiles, before the chart; it ignores the stepper (dashboard.md). */}
      <UpcomingCard />

      <Section busy={cashFlow.isFetching && !cashFlow.isPending}>
        {/* The chart draws the heading beside its view toggle; every other state shows it alone. */}
        {!chartShown && cashFlowHeading}
        {!chartShown && cashFlowAlert}
        {cashFlow.data ? (
          chartShown ? (
            <CashFlowChart
              heading={cashFlowHeading}
              notice={
                <>
                  {cashFlowAlert}
                  <ExcludedNotice report={cashFlow.data} period={windowText} />
                </>
              }
              months={cashFlow.data.months}
              shownMonth={month}
              onShowMonth={(m) => {
                setFromChart(true);
                setMonth(m);
              }}
            />
          ) : (
            <>
              <ExcludedNotice report={cashFlow.data} period={windowText} />
              <Empty />
            </>
          )
        ) : cashFlowNotAvailable ? (
          <NotAvailable />
        ) : cashFlow.isError ? null : (
          <Loading />
        )}
      </Section>

      <Section busy={spending.isFetching && !spending.isPending}>
        <div className="flex items-center gap-3">
          <h2 className="text-base font-semibold">
            {t("dashboard.spending")}
            <Separation />
            <span className="text-muted-foreground ml-2 text-sm font-normal">{names.inText(month)}</span>
          </h2>
          {members.length > 1 && (
            <>
              <label htmlFor="spending-member" className="sr-only">
                {t("dashboard.memberFilter")}
              </label>
              <select
                id="spending-member"
                value={member?.id ?? ""}
                onChange={(e) => setMemberId(e.target.value || undefined)}
                className="border-input focus-visible:ring-focus-ring ml-auto h-8 rounded-md border bg-transparent px-3 text-sm outline-none focus-visible:ring-[3px]"
              >
                <option value="">{t("dashboard.memberAll")}</option>
                <MemberOptions members={members} />
              </select>
            </>
          )}
        </div>
        {spending.isError && !spendingNotAvailable && (
          <LoadError error={spending.error} onRetry={() => void spending.refetch()} />
        )}
        {spending.data ? (
          <>
            <ExcludedNotice report={spending.data} period={names.inText(month)} />
            {spendingIsEmpty(spending.data) ? (
              <Empty member={shownMember} />
            ) : (
              <SpendingByGroup spending={spending.data} month={month} member={shownMember} />
            )}
          </>
        ) : spendingNotAvailable ? (
          <NotAvailable />
        ) : spending.isError ? null : (
          <Loading />
        )}
      </Section>
    </section>
  );
}
