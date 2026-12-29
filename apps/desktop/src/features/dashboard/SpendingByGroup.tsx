import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import type { BreakdownDto, MemberDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { DrillDownLink } from "@/components/report/DrillDownLink";
import { ReportAmount, isNegative } from "@/components/report/ReportAmount";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { percentText } from "@/lib/percent";

/**
 * dashboard.md "Gastos por grupo": the top-level expense groups (rolled up) in the DTO's order,
 * largest first. A table whose every value is labelled, so no legend or tooltip (MASTER §8).
 * The bar's length is `share.bp` handed to CSS: TS does no arithmetic.
 */
export function SpendingByGroup({
  spending,
  month,
  member,
}: {
  spending: BreakdownDto;
  month: string;
  /** The member the card is filtered by (dashboard.md "Member filter"); none for everyone. */
  member?: MemberDto;
}) {
  const { t, i18n } = useTranslation();
  const names = usePeriodNames();
  const groups = spending.rows.filter((r) => r.category.depth === 0);
  return (
    <table className="w-full text-sm">
      <caption className="sr-only">
        {member
          ? t("dashboard.spendingCaptionBy", { member: member.displayName, month: names.inText(month) })
          : t("dashboard.spendingCaption", { month: names.inText(month) })}
      </caption>
      <thead className="sr-only">
        <tr>
          <th scope="col">{t("dashboard.group")}</th>
          <th scope="col">{t("dashboard.amount")}</th>
          <th scope="col">{t("dashboard.share")}</th>
        </tr>
      </thead>
      <tbody>
        {groups.map(({ category, amount, share }) => {
          const credit = isNegative(amount);
          return (
            <tr key={category.id} {...CUT_ROW} className="h-9">
              <th scope="row" className="w-[180px] max-w-[180px] overflow-hidden pr-3 text-left font-normal">
                <DrillDownLink
                  search={{ categoryId: category.id, month, ...(member ? { memberId: member.id } : {}) }}
                  label={t("dashboard.groupLink", { group: category.name, month: names.inText(month) })}
                  focusable
                >
                  {/* Inline-block: a block inside the inline link would leave the link no box to draw
                      its focus ring on. An inline-block takes no underline from its link, so it
                      carries the link's hover/focus underline itself. */}
                  <CutText className="inline-block max-w-full align-top underline-offset-2 [a:focus-visible>&]:underline [a:hover>&]:underline">
                    {category.name}
                  </CutText>
                </DrillDownLink>
              </th>
              <td className="pr-3">
                <div className="flex items-center gap-3">
                  <div className="w-40 shrink-0" aria-hidden>
                    {share && !credit && (
                      <div
                        data-testid="share-bar"
                        className="bg-chart-2 h-3 rounded-r-sm"
                        style={
                          {
                            "--share-bp": share.bp,
                            width: "min(calc(var(--share-bp, 0) * 0.01%), 100%)",
                          } as CSSProperties
                        }
                      />
                    )}
                  </div>
                  <span className="ml-auto text-right tabular-nums">
                    <ReportAmount money={amount} expense />
                  </span>
                </div>
              </td>
              <td className={share ? "text-right tabular-nums" : "text-muted-foreground text-right"}>
                {share ? percentText(share, i18n.language) : "—"}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
