import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { CUT_ROW, CutText } from "@/components/CutText";
import { Button } from "@/components/ui/button";

import { useCount } from "../useCount";

/**
 * "Importar {n} en {cuenta}", or without the account for a workbook, which can write to several.
 * `isStopped` it is `aria-disabled` but still takes a press, which goes to what stops it. The account is cut when it is long, never the count.
 */
export function PrimaryButton({
  account,
  transactions,
  unresolved,
  isStopped,
  isBusy,
  onClick,
  ref,
  ...described
}: {
  account?: string;
  transactions: number;
  unresolved: number;
  isStopped: boolean;
  isBusy: boolean;
  onClick: () => void;
  "aria-describedby"?: string;
  ref: Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  const n = useCount();
  const nameFor = (shown: string) =>
    transactions > 0 ? t("import.review.commit", { n: transactions, account: shown }) : t("import.review.commitNone", { account: shown });
  const isNothing = transactions === 0 && unresolved === 0;
  const inBook = () => (transactions > 0 ? t("import.review.commitBook", { count: transactions, n: n(transactions) }) : t("import.review.commitLoading"));
  return (
    <Button
      {...described}
      {...CUT_ROW}
      ref={ref}
      aria-label={isNothing || account === undefined ? undefined : nameFor(account)}
      aria-disabled={isStopped || undefined}
      aria-busy={isBusy || undefined}
      onClick={onClick}
      className="max-w-80 min-w-0 gap-1 aria-disabled:opacity-50"
    >
      {isNothing ? (
        t("import.review.commitNothing")
      ) : account === undefined ? (
        inBook()
      ) : (
        <>
          <span className="shrink-0">{nameFor("").trimEnd()}</span>
          <CutText className="min-w-0">{account}</CutText>
        </>
      )}
    </Button>
  );
}
