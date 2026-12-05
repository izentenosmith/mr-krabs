import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { CircleAlert } from "lucide-react";
import type { CashFlowMonthDto } from "@mr-krabs/api-client";

import { ReportAmount, isNegative } from "@/components/report/ReportAmount";
import { cn } from "@/lib/utils";

function Tile({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <div className="bg-card flex flex-col gap-1 rounded-lg border p-4">
      <p className="text-muted-foreground text-xs">{caption}</p>
      {children}
    </div>
  );
}

const hero = "text-[28px] leading-9 font-semibold tabular-nums whitespace-nowrap";

/**
 * dashboard.md stat tiles for the shown month: income, expenses (a credit when negative),
 * savings and investment with its rate, and free cash flow (a deficit when negative). Every
 * value is the month's `display` as received. Two columns under 1280px of content, four above.
 */
export function StatTiles({ month, busy }: { month: CashFlowMonthDto; busy?: boolean }) {
  const { t } = useTranslation();
  const deficit = isNegative(month.freeCashFlow);
  return (
    <div className="@container" aria-busy={busy || undefined}>
      <div className="grid grid-cols-2 gap-4 @min-[1280px]:grid-cols-4">
        <Tile caption={t("dashboard.income")}>
          <p className={hero}>{month.income.display}</p>
        </Tile>
        <Tile caption={t("dashboard.expense")}>
          <p className={hero}>
            <ReportAmount money={month.expense} expense />
          </p>
        </Tile>
        <Tile caption={t("dashboard.saved")}>
          <p className={hero}>{month.saved.display}</p>
          <p className="text-muted-foreground text-xs">
            {month.savingsRate ? t("dashboard.rateOf", { rate: month.savingsRate.display }) : t("dashboard.noRate")}
          </p>
        </Tile>
        <Tile caption={t("dashboard.free")}>
          <p className={cn(hero, deficit && "text-destructive flex items-center gap-2")}>
            {deficit && <CircleAlert aria-hidden className="size-5 shrink-0" />}
            {month.freeCashFlow.display}
            {deficit && <span className="text-sm font-medium">{t("dashboard.deficit")}</span>}
          </p>
        </Tile>
      </div>
    </div>
  );
}
