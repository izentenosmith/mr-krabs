import { useId, type ReactNode, type Ref } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlert, InboxIcon, InfoIcon, TriangleAlert } from "lucide-react";
import type { CardCycleDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { cn } from "@/lib/utils";

import type { CardPlanDto, CardSummary, LimitState } from "./wire";

const hero = "text-[28px] leading-9 font-semibold tabular-nums whitespace-nowrap";
const extra = "text-muted-foreground text-xs";

function Tile({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <div className="bg-card flex flex-col gap-1 rounded-lg border p-4">
      <p className="text-muted-foreground text-xs">{caption}</p>
      {children}
    </div>
  );
}

const LIMIT_TONE: Record<LimitState, { text: string; fill: string }> = {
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
  summary: CardSummary;
  busy?: boolean;
  onEditCard: () => void;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const day = names.dayOfMonth;
  const state = summary.limitState ?? "ok";
  const tone = LIMIT_TONE[state];
  return (
    <div className="grid grid-cols-2 gap-4" aria-busy={busy || undefined}>
      <Tile caption={t("cards.billed")}>
        {summary.closed ? (
          <>
            <p className={hero}>{summary.closed.billed.display}</p>
            <p className={extra}>{t("cards.payBefore", { date: day(summary.closed.dueDate) })}</p>
            <p className={extra}>{t("cards.cycle", { from: day(summary.closed.from), to: day(summary.closed.to) })}</p>
          </>
        ) : (
          <>
            <p className={hero}>—</p>
            <p className={extra}>{t("cards.noCycle")}</p>
            <Button variant="ghost" size="sm" className="self-start" onClick={onEditCard}>
              {t("cards.editCard")}
            </Button>
          </>
        )}
      </Tile>
      <Tile caption={t("cards.currentCycle")}>
        {summary.open ? (
          <>
            <p className={hero}>{summary.open.billed.display}</p>
            <p className={extra}>
              {t("cards.closes", { from: day(summary.open.from), to: day(summary.open.to), date: day(summary.open.to) })}
            </p>
          </>
        ) : (
          <p className={hero}>—</p>
        )}
      </Tile>
      <Tile caption={t("cards.used")}>
        <p className={hero}>{summary.used.display}</p>
        {summary.usedShare && (
          <>
            <div
              role="meter"
              aria-label={t("cards.used")}
              aria-valuemin={0}
              aria-valuemax={10000}
              aria-valuenow={summary.usedShare.bp}
              aria-valuetext={summary.usedShare.display}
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
              <span>{summary.usedShare.display}</span>
              {state === "near" && <span className="font-medium">{t("cards.nearLimit")}</span>}
              {state === "over" && <span className="font-medium">{t("cards.overLimit")}</span>}
            </p>
          </>
        )}
      </Tile>
      <Tile caption={t("cards.available")}>
        <p className={hero}>{summary.available?.display ?? "—"}</p>
        <p className={extra}>
          {summary.creditLimit ? t("cards.ofLimit", { limit: summary.creditLimit.display }) : t("cards.noLimit")}
        </p>
      </Tile>
    </div>
  );
}

const billed = (cycle: CardCycleDto | null) => cycle?.billed.display ?? "—";

/** "Sección en dólares": its own cycles in USD and the note for Rust's `linked.state`. */
export function UsdSection({ summary, name, busy }: { summary: CardSummary; name: string; busy?: boolean }) {
  const { t } = useTranslation();
  const linked = summary.linked;
  if (!linked) return null;
  const state = linked.state ?? "notIncluded";
  return (
    <section
      aria-label={t("cards.usdSection", { name })}
      aria-busy={busy || undefined}
      className="bg-card flex flex-col gap-2 rounded-lg border p-4"
    >
      <h3 className="text-sm font-medium">{t("cards.usdSection", { name })}</h3>
      <p className="text-sm tabular-nums">
        {t("cards.usdBilledLine", { billed: billed(linked.closed), open: billed(linked.open) })}
      </p>
      <p className={cn(extra, "flex items-start gap-1.5")}>
        <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
        <span>
          {state === "included" ? t("cards.usdIncluded") : state === "noRate" ? t("cards.usdNoRate") : t("cards.usdNotIncluded")}
          {state === "noRate" && (
            <>
              {" "}
              <a href="#/rates" className="text-foreground underline">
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
export function PlansCard({
  plans,
  categoryName,
  busy,
  onView,
  planRef,
}: {
  plans: CardPlanDto[];
  categoryName: (id: string) => string | undefined;
  busy?: boolean;
  onView: (plan: CardPlanDto) => void;
  /** Rows are found by `data-plan-id` for focus after a save or delete (DEC-112). */
  planRef?: Ref<HTMLDivElement>;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const titleId = useId();
  return (
    <div ref={planRef} className="bg-card flex flex-col gap-3 rounded-lg border p-4" aria-busy={busy || undefined}>
      <h3 id={titleId} className="text-sm font-medium">
        {t("cards.installments")}
      </h3>
      {plans.length === 0 ? (
        <p className="text-muted-foreground flex items-center gap-2 text-sm">
          <InboxIcon aria-hidden className="size-4" />
          {t("cards.noInstallments")}
        </p>
      ) : (
        <table aria-labelledby={titleId} className="w-full text-[13px]">
          <thead className="text-muted-foreground text-xs">
            <tr className="h-9 border-b text-left">
              <th className="px-2 font-normal">{t("cards.colPurchase")}</th>
              <th className="px-2 font-normal">{t("cards.colCategory")}</th>
              <th className="px-2 font-normal">{t("cards.colInstallment")}</th>
              <th className="px-2 text-right font-normal">{t("cards.colAmount")}</th>
              <th className="px-2 text-right font-normal">{t("cards.colRemaining")}</th>
            </tr>
          </thead>
          <tbody>
            {plans.map((plan) => {
              const date = names.dayInText(plan.purchaseDate);
              return (
                <tr key={plan.entryId} className="h-9 border-b last:border-b-0">
                  <td className="px-2">
                    <button
                      type="button"
                      data-plan-id={plan.entryId}
                      aria-haspopup="dialog"
                      aria-label={t("cards.seePurchase", { description: plan.description, date })}
                      onClick={() => onView(plan)}
                      className="focus-visible:ring-ring/50 rounded-sm text-left outline-none hover:underline focus-visible:ring-[3px]"
                    >
                      {plan.description}{" "}
                      <span className="text-muted-foreground text-xs">{names.dayOfMonth(plan.purchaseDate)}</span>
                    </button>
                  </td>
                  <td className="px-2">{plan.categoryId && categoryName(plan.categoryId)}</td>
                  <td className="px-2">
                    <span>{t("cards.kOfN", { k: plan.nextNumber, n: plan.installments })}</span>{" "}
                    <span className="text-muted-foreground text-xs">{names.shortWithYear(plan.nextDueMonth)}</span>
                  </td>
                  <td className="px-2 text-right tabular-nums">{plan.installmentAmount.display}</td>
                  <td className="px-2 text-right tabular-nums">{plan.remaining.display}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </div>
  );
}
