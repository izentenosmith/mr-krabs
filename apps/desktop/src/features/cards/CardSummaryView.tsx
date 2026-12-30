import { Fragment, useId, useImperativeHandle, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlert, InboxIcon, InfoIcon, TriangleAlert } from "lucide-react";
import type { CardCycleDto, CardLimitState, CardPlanDto, CardSummaryDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { StatTile, heroFigure } from "@/components/report/StatTile";
import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { percentText } from "@/lib/percent";
import { cn } from "@/lib/utils";
import { useWindowRows } from "@/lib/windowRows";


const extra = "text-muted-foreground text-xs";


const LIMIT_TONE: Record<CardLimitState, { text: string; fill: string }> = {
  ok: { text: "", fill: "bg-primary" },
  near: { text: "text-warning", fill: "bg-warning" },
  over: { text: "text-destructive", fill: "bg-destructive" },
};

/**
 * The card page's tiles (pages/cards.md Layout): every value is `card_summary`'s `display` as
 * received; the meter's width is Rust's `usedShare.bp` handed to CSS and its tone Rust's
 * `limitState` (DEC-118) — TS compares nothing.
 */
export function CardTiles({
  summary,
  busy,
  onEditCard,
}: {
  summary: CardSummaryDto;
  busy?: boolean;
  onEditCard: () => void;
}) {
  const { t, i18n } = useTranslation();
  const names = usePeriodNames();
  const day = names.dayOfMonth;
  const state = summary.limitState ?? "ok";
  const tone = LIMIT_TONE[state];
  return (
    <div className="grid grid-cols-2 gap-4" aria-busy={busy || undefined}>
      <StatTile caption={t("cards.billed")}>
        {summary.closed ? (
          <>
            <p className={heroFigure}>{summary.closed.billed.display}</p>
            <p className={extra}>{t("cards.payBefore", { date: day(summary.closed.dueDate) })}</p>
            <p className={extra}>{t("cards.cycle", { from: day(summary.closed.from), to: day(summary.closed.to) })}</p>
          </>
        ) : (
          <>
            <p className={heroFigure}>—</p>
            <p className={extra}>{t("cards.noCycle")}</p>
            <Button variant="ghost" size="sm" className="self-start" onClick={onEditCard}>
              {t("cards.editCard")}
            </Button>
          </>
        )}
      </StatTile>
      <StatTile caption={t("cards.currentCycle")}>
        {summary.open ? (
          <>
            <p className={heroFigure}>{summary.open.billed.display}</p>
            <p className={extra}>
              {t("cards.closes", { from: day(summary.open.from), to: day(summary.open.to), date: day(summary.open.to) })}
            </p>
          </>
        ) : (
          <p className={heroFigure}>—</p>
        )}
      </StatTile>
      <StatTile caption={t("cards.used")}>
        <p className={heroFigure}>{summary.used.display}</p>
        {summary.usedShare && (
          <>
            <div
              role="meter"
              aria-label={t("cards.used")}
              aria-valuemin={0}
              aria-valuemax={10000}
              aria-valuenow={summary.usedShare.bp}
              aria-valuetext={percentText(summary.usedShare, i18n.language)}
              className="bg-muted h-2 overflow-hidden rounded-full"
            >
              <div
                className={cn("h-full", tone.fill)}
                style={
                  {
                    "--share-bp": summary.usedShare.bp,
                    width: "min(calc(var(--share-bp, 0) * 0.01%), 100%)",
                  } as React.CSSProperties
                }
              />
            </div>
            <p className={cn("flex items-center gap-1 text-xs tabular-nums", tone.text || "text-muted-foreground")}>
              {state === "near" && <TriangleAlert aria-hidden className="size-3.5" />}
              {state === "over" && <CircleAlert aria-hidden className="size-3.5" />}
              <span>{percentText(summary.usedShare, i18n.language)}</span>
              {state === "near" && <span className="font-medium">{t("cards.nearLimit")}</span>}
              {state === "over" && <span className="font-medium">{t("cards.overLimit")}</span>}
            </p>
          </>
        )}
      </StatTile>
      <StatTile caption={t("cards.available")}>
        <p className={heroFigure}>{summary.available?.display ?? "—"}</p>
        <p className={extra}>
          {summary.creditLimit ? t("cards.ofLimit", { limit: summary.creditLimit.display }) : t("cards.noLimit")}
        </p>
      </StatTile>
    </div>
  );
}

const billed = (cycle: CardCycleDto | null) => cycle?.billed.display ?? "—";

/** "Sección en dólares": its own cycles in USD and the note for Rust's `linked.state`. */
export function UsdSection({ summary, name, busy }: { summary: CardSummaryDto; name: string; busy?: boolean }) {
  const { t } = useTranslation();
  const linked = summary.linked;
  if (!linked) return null;
  // Rust answers `included` or `noRate` (cards.md); the type still names a third it no longer sends.
  const isIncluded = linked.state === "included";
  return (
    <section
      aria-label={t("cards.usdSection", { name })}
      aria-busy={busy || undefined}
      className="bg-card flex flex-col gap-2 rounded-lg border p-4"
    >
      <h2 className="text-base font-semibold">{t("cards.usdSection", { name })}</h2>
      <p className="text-sm tabular-nums">
        {t("cards.usdBilledLine", { billed: billed(linked.closed), open: billed(linked.open) })}
      </p>
      <p className={cn(extra, "flex items-start gap-1.5")}>
        <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
        <span>
          {t(isIncluded ? "cards.usdIncluded" : "cards.usdNoRate")}
          {!isIncluded && (
            <>
              {" "}
              <a
                href="#/rates"
                className="text-primary focus-visible:ring-focus-ring rounded-sm underline outline-none focus-visible:ring-[3px]"
              >
                {t("cards.addRates")}
              </a>
            </>
          )}
        </span>
      </p>
    </section>
  );
}

/** "Cuotas pendientes": Rust's plans in Rust's order; each row's one control is "Ver compra". */
/** A plan row's height (`h-9`), for the window of rows. */
const ROW_HEIGHT = 36;

export function PlansCard({
  plans,
  categoryName,
  busy,
  onView,
  planRef,
  reveal,
}: {
  plans: CardPlanDto[];
  categoryName: (id: string) => string | undefined;
  busy?: boolean;
  onView: (plan: CardPlanDto) => void;
  /** Rows are found by `data-plan-id` for focus after a save or delete (DEC-112). */
  planRef?: Ref<HTMLDivElement>;
  /** Brings an unrendered plan into the window (past 50), so focus can reach it; says whether it scrolled. */
  reveal?: Ref<(index: number) => boolean>;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const titleId = useId();
  // Past 50 plans only the rows near the window render (cards.md "Scrolling", R3).
  const rows = useWindowRows<HTMLTableSectionElement>(plans.length, ROW_HEIGHT);
  useImperativeHandle(reveal, () => rows.scrollToIndex, [rows.scrollToIndex]);
  return (
    <div ref={planRef} className="bg-card flex flex-col gap-3 rounded-lg border p-4" aria-busy={busy || undefined}>
      <h2 id={titleId} className="text-base font-semibold">
        {t("cards.installments")}
      </h2>
      {plans.length === 0 ? (
        <p className="text-muted-foreground flex items-center gap-2 text-sm">
          <InboxIcon aria-hidden className="size-4" />
          {t("cards.noInstallments")}
        </p>
      ) : (
        // Compra and Categoría share the width the other columns leave, and cut (rows stay 36px).
        <table aria-labelledby={titleId} aria-rowcount={plans.length + 1} className="w-full text-[13px] whitespace-nowrap">
          <thead className="text-muted-foreground text-xs">
            <tr aria-rowindex={1} className="h-9 border-b text-left">
              <th className="w-3/5 px-2 font-medium">{t("cards.colPurchase")}</th>
              <th className="w-2/5 px-2 font-medium">{t("cards.colCategory")}</th>
              <th className="px-2 font-medium">{t("cards.colInstallment")}</th>
              <th className="px-2 text-right font-medium">{t("cards.colAmount")}</th>
              <th className="px-2 text-right font-medium">{t("cards.colRemaining")}</th>
            </tr>
          </thead>
          <tbody ref={rows.ref}>
            {rows.items.map(({ index: i, padBefore }) => {
              const plan = plans[i]!;
              const date = names.dayInText(plan.purchaseDate);
              return (
                <Fragment key={plan.entryId}>
                  {padBefore > 0 && <tr aria-hidden style={{ height: padBefore }} />}
                  <tr data-window-index={i} aria-rowindex={i + 2} {...CUT_ROW} className="h-9 border-b last:border-b-0">
                    <td className="max-w-0 px-2">
                      <button
                        type="button"
                        data-plan-id={plan.entryId}
                        aria-haspopup="dialog"
                        aria-label={t("cards.seePurchase", { description: plan.description, date })}
                        onClick={() => onView(plan)}
                        className="focus-visible:ring-focus-ring flex max-w-full items-baseline gap-1 rounded-sm text-left outline-none hover:underline focus-visible:ring-[3px]"
                      >
                        <CutText label={t("cards.colPurchase")}>{plan.description}</CutText>{" "}
                        <span className="text-muted-foreground text-xs">{names.dayOfMonth(plan.purchaseDate)}</span>
                      </button>
                    </td>
                    <td className="max-w-0 px-2">
                      {plan.categoryId && (
                        <CutText className="block" label={t("cards.colCategory")}>
                          {categoryName(plan.categoryId)}
                        </CutText>
                      )}
                    </td>
                    <td className="px-2">
                      <span>{t("cards.kOfN", { k: plan.nextNumber, n: plan.installments })}</span>{" "}
                      <span className="text-muted-foreground text-xs">{names.shortWithYear(plan.nextDueMonth)}</span>
                    </td>
                    <td className="px-2 text-right tabular-nums">{plan.installmentAmount.display}</td>
                    <td className="px-2 text-right tabular-nums">{plan.remaining.display}</td>
                  </tr>
                </Fragment>
              );
            })}
            {rows.padBottom > 0 && <tr aria-hidden style={{ height: rows.padBottom }} />}
          </tbody>
        </table>
      )}
    </div>
  );
}
