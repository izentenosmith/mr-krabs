import { useTranslation } from "react-i18next";
import { CircleAlert } from "lucide-react";
import type { CashFlowMonthDto } from "@mr-krabs/api-client";

import { ReportAmount, isNegative } from "@/components/report/ReportAmount";
import { StatTile, heroFigure } from "@/components/report/StatTile";
import { percentText } from "@/lib/percent";
import { cn } from "@/lib/utils";


/**
 * dashboard.md stat tiles for the shown month: income, expenses (a credit when negative),
 * savings and investment with its rate, and free cash flow (a deficit when negative). Every
 * value is the month's `display` as received. Two columns under 1280px of content, four above.
 */
export function StatTiles({ month, busy }: { month: CashFlowMonthDto; busy?: boolean }) {
  const { t, i18n } = useTranslation();
  const deficit = isNegative(month.freeCashFlow);
  return (
    <div className="@container" aria-busy={busy || undefined}>
      <div className="grid grid-cols-2 gap-4 @min-[1280px]:grid-cols-4">
        <StatTile caption={t("dashboard.income")}>
          <p className={heroFigure}>{month.income.display}</p>
        </StatTile>
        <StatTile caption={t("dashboard.expense")}>
          <p className={heroFigure}>
            <ReportAmount money={month.expense} expense tabStop />
          </p>
        </StatTile>
        <StatTile caption={t("dashboard.saved")}>
          <p className={heroFigure}>{month.saved.display}</p>
          <p className="text-muted-foreground text-xs">
            {month.savingsRate ? t("dashboard.rateOf", { rate: percentText(month.savingsRate, i18n.language) }) : t("dashboard.noRate")}
          </p>
        </StatTile>
        <StatTile caption={t("dashboard.free")}>
          <p className={cn(heroFigure, deficit && "text-destructive flex items-center gap-2")}>
            {deficit && <CircleAlert aria-hidden className="size-5 shrink-0" />}
            {month.freeCashFlow.display}
            {deficit && <span className="text-sm font-medium">{t("dashboard.deficit")}</span>}
          </p>
        </StatTile>
      </div>
    </div>
  );
}
