import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ImportBalanceDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { Card } from "@/components/ui/card";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import type { RuleNames } from "@/features/rules/names";
import { EmptyLine } from "@/features/rules/SectionCard";
import { cn } from "@/lib/utils";

const AMOUNTS = ["before", "after", "today"] as const;

/** "Saldos": the opening balances that this import changes. `isBusy`: they are about to be others (R9 a). */
export function BalancesCard({ balances, names, isBusy }: { balances: ImportBalanceDto[]; names: RuleNames; isBusy: boolean }) {
  const { t } = useTranslation();
  const dates = usePeriodNames();
  return (
    <Card aria-busy={isBusy || undefined} className="gap-0 rounded-lg p-1 shadow-none">
      {balances.length === 0 ? (
        <EmptyLine>{t("import.workbook.balances.empty")}</EmptyLine>
      ) : (
        <>
          <table className="w-full text-sm">
            <thead className="text-muted-foreground text-xs">
              <tr className="border-b">
                <th scope="col" className="w-full p-2 text-left font-medium">
                  {t("import.workbook.balances.account")}
                </th>
                {AMOUNTS.map((column) => (
                  <th key={column} scope="col" className="min-w-36 p-2 text-right font-medium whitespace-nowrap">
                    {t(`import.workbook.balances.${column}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {balances.map((b) => (
                <tr key={b.accountId} {...CUT_ROW} className="border-b align-top">
                  <td className="w-full max-w-0 p-2">
                    <CutText className="block">{names.account(b.accountId).name}</CutText>
                  </td>
                  {b.openingBefore ? (
                    <Amount date={b.openingBeforeDate && dates.dayShortYear(b.openingBeforeDate)}>{b.openingBefore.display}</Amount>
                  ) : (
                    <Amount className="text-muted-foreground">{t("import.workbook.balances.none")}</Amount>
                  )}
                  <Amount date={dates.dayShortYear(b.openingAfterDate)}>{b.openingAfter.display}</Amount>
                  <Amount>{b.today.display}</Amount>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="text-muted-foreground p-2 text-xs">{t("import.workbook.balances.hint")}</p>
        </>
      )}
    </Card>
  );
}

function Amount({ date, className, children }: { date?: string | null; className?: string; children: ReactNode }) {
  return (
    <td className={cn("p-2 text-right whitespace-nowrap tabular-nums", className)}>
      {children}
      {date && <span className="text-muted-foreground block text-xs">{date}</span>}
    </td>
  );
}
