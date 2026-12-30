import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type { MoneyDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";

/** Whether Rust sent a negative amount: read from the sign of `minor`'s text, no arithmetic. */
export function isNegative(money: MoneyDto): boolean {
  return money.minor.startsWith("-");
}

/** Whether Rust sent zero ("0", or a "-0" spelling): read from `minor`'s text, no arithmetic. */
export function isZero(money: MoneyDto): boolean {
  return /^-?0+$/.test(money.minor);
}

/** A credit: an expense actual or expense total that Rust sent negative (budget.md credit rule). */
export function isCredit(money: MoneyDto, expense: boolean): boolean {
  return expense && isNegative(money);
}

/** " crédito" for a credit, else "": appended to accessible names that start with `display`. */
export function creditSuffix(money: MoneyDto, expense: boolean, t: TFunction): string {
  return isCredit(money, expense) ? ` ${t("report.credit")}` : "";
}

/**
 * A report amount (MASTER §2 "Report grids"): `display` as received, `foreground`, never
 * re-signed. `expense` marks an expense actual/total, where a negative amount is a credit and
 * shows a visible "crédito" with its explanation, in its row's tooltip (MASTER §5.1): the row's
 * focused control opens it, in a report grid only the cell that holds the word. `tabStop`: there is no such control, so the word itself takes focus.
 */
export function ReportAmount({ money, expense = false, tabStop = false }: { money: MoneyDto; expense?: boolean; tabStop?: boolean }) {
  const { t } = useTranslation();
  return (
    <span className="tabular-nums">
      {money.display}
      {isCredit(money, expense) && (
        <span {...(tabStop && CUT_ROW)}>
          <CutText
            word
            explanation={t("report.creditHint")}
            className="text-muted-foreground focus-visible:ring-focus-ring ml-1 rounded-sm text-xs outline-none focus-visible:ring-[3px]"
            {...(tabStop && { tabIndex: 0 })}
          >
            {t("report.credit")}
          </CutText>
        </span>
      )}
    </span>
  );
}
