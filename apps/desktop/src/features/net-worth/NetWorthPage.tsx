import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox } from "lucide-react";
import { api, type AccountInput, type NetWorthDto, type NetWorthPointDto } from "@mr-krabs/api-client";

import { keepPreviousInLens, useLens } from "@/features/lens/lens";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle, focusPageTitle } from "@/components/PageTitle";
import { ExcludedNotice } from "@/components/report/ExcludedNotice";
import { PeriodStepper } from "@/components/report/PeriodStepper";
import { Button } from "@/components/ui/button";
import { AccountDialog } from "@/features/accounts/AccountDialog";
import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";
import { useShownMonth } from "@/features/period/usePeriod";
import { usePeople } from "@/features/shell/bootstrap";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { isNotImplemented } from "@/lib/api-errors";
import { monthWindow } from "@/lib/period";
import { cn } from "@/lib/utils";

import { NetWorthChart } from "./NetWorthChart";

export { setNetWorthView } from "./NetWorthChart";


/** X-103: Rust's "no accounts with a balance" flag, added to `NetWorthDto` by F2 (absent = false). */
const isEmpty = (dto: NetWorthDto) => (dto as NetWorthDto & { isEmpty?: boolean }).isEmpty === true;

function Loading({ className }: { className?: string }) {
  const { t } = useTranslation();
  return (
    <p aria-busy className={cn("text-muted-foreground text-sm", className)}>
      {t("shell.loading")}
    </p>
  );
}

function Tile({ caption, children }: { caption: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="bg-card flex flex-col gap-1 rounded-lg border p-4">
      <h2 id={id} className="text-muted-foreground text-xs font-normal">
        {caption}
      </h2>
      <p className="text-[28px] leading-9 font-semibold whitespace-nowrap tabular-nums">{children}</p>
    </section>
  );
}

/** Activos, Pasivos and Patrimonio neto of the shown month, as received (MASTER §1.2: no sign added). */
function Tiles({ point, busy }: { point: NetWorthPointDto; busy: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="@container" aria-busy={busy || undefined}>
      <div className="grid grid-cols-2 gap-4 @min-[1280px]:grid-cols-3">
        <Tile caption={t("netWorth.assets")}>{point.assets.display}</Tile>
        <Tile caption={t("netWorth.liabilities")}>{point.liabilities.display}</Tile>
        <Tile caption={t("netWorth.net")}>{point.netWorth.display}</Tile>
      </div>
    </div>
  );
}

/** net-worth.md: Patrimonio — the shown month's tiles and the 12 month-ends ending with it (DEC-115). */
export function NetWorthPage() {
  const { t } = useTranslation();
  const view = useLens();
  const names = usePeriodNames();
  const qc = useQueryClient();
  const titleId = useId();
  const [month, setMonth] = useShownMonth();
  // Enter in the plot keeps the previous window (tiles too, DEC-115 #23) while the new one loads.
  const [fromChart, setFromChart] = useState(false);
  const window12 = monthWindow(month);
  const people = usePeople();
  const netWorth = useQuery({
    queryKey: ["report", "netWorth", { ...window12, view }],
    queryFn: () => api.report.netWorth({ ...window12, view }),
    placeholderData: fromChart ? keepPreviousInLens(view) : undefined,
  });
  const retry = useRef<HTMLButtonElement>(null);
  const newAccount = useRef<HTMLButtonElement>(null);
  const [creating, setCreating] = useState(false);
  const notAvailable = netWorth.isError && isNotImplemented(netWorth.error);
  const empty = !!netWorth.data && isEmpty(netWorth.data);
  const chartShown = !!netWorth.data && !empty;

  // After Enter: once the new window answers, focus leaves the plot only when the plot is
  // replaced: to Reintentar on an error, else to the title (the stepper is disabled, net-worth.md).
  useEffect(() => {
    if (!fromChart || netWorth.isPlaceholderData || netWorth.isFetching) return;
    setFromChart(false);
    if (chartShown) return;
    if (netWorth.isError && !notAvailable) retry.current?.focus();
    else focusPageTitle();
  }, [fromChart, netWorth.isPlaceholderData, netWorth.isFetching, netWorth.isError, notAvailable, chartShown]);

  // NOT_IMPLEMENTED disables the stepper (native `disabled`, which drops focus): focus that was
  // on it, or fell to the body, goes to the page title (net-worth.md Focus, R11 d).
  const stepperDisabled = notAvailable && !netWorth.data;
  const stepperBox = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!stepperDisabled) return;
    const active = document.activeElement;
    if (!active || active === document.body || stepperBox.current?.contains(active)) focusPageTitle();
  }, [stepperDisabled]);

  const shown = netWorth.data?.points.find((p) => p.month === month) ?? netWorth.data?.points.at(-1);
  const heading = (
    <h2 id={titleId} className="text-base font-semibold">
      {t("netWorth.net")}{" "}
      <span className="text-muted-foreground text-sm font-normal">
        · {t("period.range", { from: names.shortWithYear(window12.from), to: names.shortWithYear(window12.to) })}
      </span>
    </h2>
  );
  const alert =
    netWorth.isError && !notAvailable ? (
      <LoadError focusTitle error={netWorth.error} onRetry={() => void netWorth.refetch()} retryRef={retry} />
    ) : null;

  const createAccount = async (input: AccountInput) => {
    await api.account.create(input);
    setCreating(false);
    await Promise.all([
      qc.invalidateQueries({ queryKey: accountsKey }),
      qc.invalidateQueries({ queryKey: ["report", "netWorth"] }),
    ]);
    // R6 (DEC-112): the new account has no row here — the title once the page left the empty
    // state, else back to "Nueva cuenta"; nothing moves if the user moved focus meanwhile.
    const active = document.activeElement;
    if (active && active !== document.body && active !== newAccount.current) return;
    if (newAccount.current?.isConnected) newAccount.current.focus();
    else focusPageTitle();
  };

  return (
    <section data-lens-region className="flex flex-col gap-6">
      <header className="flex h-11 items-center gap-3">
        <PageTitle takeLostFocus>{t("netWorth.title")}</PageTitle>
        <div ref={stepperBox} className="ml-auto">
          <PeriodStepper
            month={month}
            onChange={(m) => {
              setFromChart(false); // a stepper change loads as usual
              setMonth(m);
            }}
            disabled={stepperDisabled}
          />
        </div>
      </header>

      {notAvailable && !netWorth.data ? (
        <NotAvailable className="bg-card rounded-lg border p-4" />
      ) : (
        <>
          {shown && chartShown ? (
            <Tiles point={shown} busy={netWorth.isPlaceholderData} />
          ) : netWorth.isPending ? (
            <Loading className="bg-card rounded-lg border p-4" />
          ) : null}

          <section
            aria-busy={(netWorth.isFetching && !netWorth.isPending) || undefined}
            className="bg-card flex flex-col gap-3 rounded-lg border p-4"
          >
            {!chartShown && heading}
            {!chartShown && alert}
            {netWorth.data ? (
              chartShown ? (
                <NetWorthChart
                  titleId={titleId}
                  heading={heading}
                  notice={
                    <>
                      {alert}
                      <ExcludedNotice report={netWorth.data} unit="accounts" />
                    </>
                  }
                  points={netWorth.data.points}
                  shownMonth={month}
                  onShowMonth={(m) => {
                    setFromChart(true);
                    setMonth(m);
                  }}
                />
              ) : (
                <div className="text-muted-foreground flex flex-col items-center gap-2 py-6 text-center">
                  <Inbox aria-hidden className="size-6" />
                  <p className="text-sm">{t("netWorth.empty")}</p>
                  <Button ref={newAccount} variant="outline" size="sm" onClick={() => setCreating(true)}>
                    {t("netWorth.newAccount")}
                  </Button>
                </div>
              )
            ) : netWorth.isError ? null : (
              <Loading />
            )}
          </section>
        </>
      )}

      {creating && (
        <AccountDialog
          state={{ mode: "create", baseCurrency: netWorth.data?.baseCurrency ?? "CLP" }}
          onOpenChange={(open) => {
            if (open) return;
            setCreating(false);
            // Closed without a write: back to "Nueva cuenta" (R11 b), after Radix's own close focus.
            setTimeout(() => newAccount.current?.focus(), 0);
          }}
          onSubmit={createAccount}
          onArchive={async () => undefined}
          onUnarchive={async () => undefined}
          people={people}
        />
      )}
    </section>
  );
}
