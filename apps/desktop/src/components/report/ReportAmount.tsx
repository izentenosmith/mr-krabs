import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type { MoneyDto } from "@mr-krabs/api-client";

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
 * shows a visible "crédito" with its explanation.
 */
export function ReportAmount({ money, expense = false }: { money: MoneyDto; expense?: boolean }) {
  const { t } = useTranslation();
  return (
    <span className="tabular-nums">
      {money.display}
      {isCredit(money, expense) && (
        <span className="text-muted-foreground ml-1 text-xs" title={t("report.creditHint")}>
          {t("report.credit")}
        </span>
      )}
    </span>
  );
}
