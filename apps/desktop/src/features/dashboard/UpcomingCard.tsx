import { useLayoutEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Clock } from "lucide-react";
import { api, type UpcomingItemDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { useLens } from "@/features/lens/lens";
import { KindLabel } from "@/features/recurring/KindLabel";
import { RECURRING_PATH } from "@/features/recurring/LaunchBanner";
import { Loading } from "@/features/recurring/Section";
import { amountText } from "@/features/recurring/text";
import { isNotImplemented } from "@/lib/api-errors";
import { useToday } from "@/lib/civilDay";
import { requestTitleFocusOnArrival } from "@/lib/page-focus";
import { cn } from "@/lib/utils";

/** pages/dashboard.md "Próximos": always from today, 30 days, at most 8 rows. */
export const UPCOMING_DAYS = 30;
const MAX_ROWS = 8;

type MonthKey = `${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12}`;

const itemKey = (i: UpcomingItemDto) =>
  i.type === "occurrence" ? `o:${i.ruleId}@${i.date}` : i.type === "installment" ? `i:${i.planId}:${i.number}` : `c:${i.accountId}@${i.date}`;

/** The kind label an item shows: a rule's own kind, else the card or installment kind. */
const kindOf = (i: UpcomingItemDto) => (i.type === "occurrence" ? i.kind : i.type === "card_due" ? "card" : "installment");

/** pages/dashboard.md "Próximos" (DEC-103 Q7): Rust's order, overdue first. */
export function UpcomingCard() {
  const { t, i18n } = useTranslation();
  const names = usePeriodNames();
  const thisYear = useToday().slice(0, 4);
  // The lens's items (DEC-202 Q7, DEC-229): a switch asks again and swaps the card to
  // "Cargando…"; an answer for a previous lens is never shown (its key is not this one).
  const view = useLens();
  const upcoming = useQuery({
    queryKey: ["report", "upcoming", { days: UPCOMING_DAYS, view }],
    queryFn: () => api.report.upcoming({ days: UPCOMING_DAYS, view }),
  });
  const notAvailable = upcoming.isError && isNotImplemented(upcoming.error);
  const items = upcoming.data?.items ?? [];
  const shown = items.slice(0, MAX_ROWS);

  const short = (ym: string) => t(`period.monthShort.${String(Number(ym.slice(5, 7))) as MonthKey}`);
  /** A window's dates: "20–25 dic", or "30 nov–2 dic" across months. */
  const dateText = (i: UpcomingItemDto) => {
    if (i.type !== "occurrence" || i.windowEnd === i.date) return names.date(i.date);
    // Another year in the window: it says it.
    if ([i.date, i.windowEnd].some((d) => d.slice(0, 4) !== thisYear)) return names.range(i.date, i.windowEnd);
    const d1 = Number(i.date.slice(8));
    const d2 = Number(i.windowEnd.slice(8));
    return i.date.slice(0, 7) === i.windowEnd.slice(0, 7)
      ? t("upcoming.windowDate", { d1, d2, month: short(i.date) })
      : t("upcoming.windowDateAcross", { d1, d2, month1: short(i.date), month2: short(i.windowEnd) });
  };

  // A refetch keeps focus on the same row's link by its id when focus was in the card; a row
  // that left passes it to the nearest row, else "Ver recurrentes" (R10, R11 a).
  const card = useRef<HTMLElement>(null);
  const seeAll = useRef<HTMLAnchorElement>(null);
  const retry = useRef<HTMLButtonElement>(null);
  // The focused row's index, while focus is in the card. A refetch keeps the same row's link
  // mounted by its item key, so focus stays on it; only a removed row needs restoring (R10).
  const focused = useRef<number | null>(null);
  const failed = upcoming.isError && !notAvailable;
  // A failed refetch keeps the rows shown under the alert (R9 a); only a card with no rows
  // swaps to "Reintentar".
  const swapped = failed && !upcoming.data;
  useLayoutEffect(() => {
    const f = focused.current;
    if (f === null || card.current?.contains(document.activeElement)) return;
    if (document.activeElement && document.activeElement !== document.body) return;
    // The card swapped to "Reintentar" while focus was in it (dashboard.md Focus).
    if (swapped) return retry.current?.focus();
    const links = Array.from(card.current?.querySelectorAll<HTMLElement>("[data-upcoming]") ?? []);
    (links[f] ?? links.at(-1) ?? seeAll.current)?.focus();
    // `failed`: Reintentar over kept rows goes when a retry succeeds, even with the same data.
  }, [upcoming.data, swapped, failed]);

  return (
    <section
      ref={card}
      aria-label={t("upcoming.title")}
      aria-busy={upcoming.isFetching || undefined}
      onFocus={(e) => {
        const row = (e.target as HTMLElement).closest<HTMLElement>("[data-upcoming]");
        // Focus on another control in the card (Reintentar) still counts as inside it: when that
        // control goes, the first row takes focus (R11 a), whichever row had it before.
        focused.current = row ? Number(row.dataset.index) : 0;
      }}
      onBlur={(e) => {
        // Focus left the region: to another element, or to blank page area (the window still has
        // focus). Switching apps (window blur) keeps it (R10).
        const to = e.relatedTarget as Node | null;
        if (to ? !card.current?.contains(to) : document.hasFocus()) focused.current = null;
      }}
      className="bg-card flex flex-col gap-3 rounded-lg border p-4"
    >
      <h2 className="text-base font-semibold">
        {t("upcoming.title")}{" "}
        <span className="text-muted-foreground text-sm font-normal">{t("upcoming.days", { n: UPCOMING_DAYS })}</span>
      </h2>
      {failed && <LoadError error={upcoming.error} retryRef={retry} onRetry={() => void upcoming.refetch()} />}
      {swapped ? null : notAvailable ? (
        <NotAvailable />
      ) : upcoming.data ? (
        items.length === 0 ? (
          <p className="text-muted-foreground text-sm">{t("upcoming.empty", { n: UPCOMING_DAYS })}</p>
        ) : (
          // One amount column for every row, as wide as the widest amount: the name gives way.
          <ul className="grid grid-cols-[5rem_6rem_minmax(0,1fr)_7rem_minmax(9rem,max-content)] gap-x-3 text-[13px]">
            {shown.map((item, index) => {
              const key = itemKey(item);
              const kind = kindOf(item);
              const name =
                item.type === "occurrence"
                  ? item.ruleName
                  : item.type === "card_due"
                    ? t("upcoming.cardDue", { card: item.accountName })
                    : t("upcoming.installment", { purchase: item.description, k: item.number, n: item.installments });
              const amount =
                item.type === "occurrence" ? amountText(t, i18n.language, item.expected) : item.type === "card_due" ? item.leftToPay.display : item.amount.display;
              const overdue = item.type !== "installment" && item.overdue;
              // Part of a card payment that is also listed: said and muted, so it is not read as
              // a second debt.
              const inPayment = item.type === "installment" && item.paymentListed;
              // Rules open Recurrentes; a card's items open the card page Rust chose (`cardId`).
              const target =
                item.type === "occurrence"
                  ? ({ to: RECURRING_PATH } as const)
                  : ({ to: "/cards/$accountId", params: { accountId: item.cardId } } as const);
              return (
                <li key={key} {...CUT_ROW} className={cn("col-span-full grid grid-cols-subgrid items-center", inPayment ? "min-h-13" : "h-9")}>
                  <span className="text-warning inline-flex items-center gap-1">
                    {overdue && (
                      <>
                        <Clock aria-hidden className="size-3.5" />
                        {t("upcoming.overdue")}
                      </>
                    )}
                  </span>
                  <span className="whitespace-nowrap">{dateText(item)}</span>
                  <div className="min-w-0">
                    <Link
                      {...target}
                      data-upcoming={key}
                      data-index={index}
                      onClick={(e) => requestTitleFocusOnArrival(e)}
                      className="block rounded-sm outline-none hover:underline focus-visible:ring-[3px] focus-visible:ring-focus-ring"
                    >
                      <CutText className="block">{name}</CutText>
                    </Link>
                    {inPayment && (
                      <CutText className="text-muted-foreground block text-xs">
                        {t("upcoming.inCardPayment", { card: item.accountName })}
                      </CutText>
                    )}
                  </div>
                  <KindLabel kind={kind} label={t(`upcoming.kind.${kind}`)} />
                  <span className={cn("text-right whitespace-nowrap tabular-nums", inPayment && "text-muted-foreground")}>
                    {amount}
                  </span>
                </li>
              );
            })}
            {items.length > MAX_ROWS && (
              <li className="text-muted-foreground col-span-full pt-1 text-xs">{t("upcoming.more", { n: items.length - MAX_ROWS })}</li>
            )}
          </ul>
        )
      ) : (
        <Loading />
      )}
      <div>
        <Button asChild variant="ghost" size="sm">
          <Link ref={seeAll} to={RECURRING_PATH} onClick={(e) => requestTitleFocusOnArrival(e)}>
            {t("upcoming.seeRecurring")}
          </Link>
        </Button>
      </div>
    </section>
  );
}
