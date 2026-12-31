import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { AccountDto, MemberDto, TxDetailDto } from "@mr-krabs/api-client";

import { usePeriodNames } from "@/features/period/usePeriodNames";

import { HiddenAccount } from "./HiddenAccount";
import { hasHiddenAccount, hiddenOwnerId, isHalfHiddenPayment, nameOf as memberName } from "./hiddenEntry";
import { InstallmentSchedule } from "./InstallmentSchedule";
import { isSettleEntry } from "./settlement";
import type { CategoryOptions } from "./TxDialog";

/** Whether a saved entry opens read-only (DEC-109): an installment purchase or an FX exchange. */
export const isReadOnly = (detail: TxDetailDto | undefined) =>
  !!detail && (detail.installment != null || detail.toAmount != null || isSettleEntry(detail));

/**
 * The read-only summary of an installment purchase or FX exchange (pages/transactions.md
 * "Edit", DEC-109): the type's fields as text, the stored schedule for a purchase.
 */
export function TxSummary({
  detail,
  accounts,
  members,
  categories,
  categoryName: nameOf,
}: {
  detail: TxDetailDto;
  accounts: AccountDto[];
  /** To name whose a hidden account is. */
  members: MemberDto[];
  categories: CategoryOptions;
  /** Archived categories included; the live options are the fallback. */
  categoryName?: (id: string) => string | undefined;
}) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const accountName = (id: string | null) => accounts.find((a) => a.id === id)?.name ?? "—";
  const from = detail.isAccountHidden ? (
    <HiddenAccount name={memberName(members, detail.hiddenAccountMemberId)} isTabStop />
  ) : (
    accountName(detail.accountId)
  );
  const to = detail.isCounterAccountHidden ? (
    <HiddenAccount name={memberName(members, detail.hiddenCounterAccountMemberId)} isTabStop />
  ) : (
    accountName(detail.toAccountId)
  );
  const hiddenOwner = memberName(members, hiddenOwnerId(detail));
  const note = !hasHiddenAccount(detail)
    ? t("tx.form.readOnlyHint")
    : hiddenOwner && t(isHalfHiddenPayment(detail) ? "tx.hidden.payment" : "tx.hidden.elsewhere", { name: hiddenOwner });
  const categoryName = (id: string | null) =>
    (id && nameOf?.(id)) ??
    [...(categories.expense ?? []), ...(categories.income ?? [])].find((c) => c.id === id)?.name ??
    "—";
  const plan = detail.installment;
  const rows: Array<[string, ReactNode]> = plan
    ? [
        [t("tx.form.card"), from],
        [t("tx.form.category"), categoryName(detail.categoryId)],
        [t("tx.form.price"), plan.price.display],
        [t("tx.form.count"), String(plan.installments)],
        [t("tx.form.installmentAmount"), plan.installmentAmount.display],
        [t("tx.form.interestCategory"), categoryName(plan.interestCategoryId)],
        [t("tx.form.budgetMode"), t(plan.budgetMode === "per_installment" ? "tx.form.perInstallment" : "tx.form.atPurchase")],
        [t("tx.form.purchaseDate"), names.dateInText(detail.date)],
      ]
    : detail.toAmount
      ? [
          [t("tx.form.from"), from],
          [t("tx.form.outAmount"), detail.amount.display],
          [t("tx.form.to"), to],
          [t("tx.form.inAmount"), detail.toAmount.display],
          [t("tx.form.date"), names.dateInText(detail.date)],
        ]
      : // A settlement or reimbursement: one currency, one amount.
        [
          [t("tx.form.from"), from],
          [t("tx.form.to"), to],
          [t("tx.form.amount"), detail.amount.display],
          [t("tx.form.date"), names.dateInText(detail.date)],
        ];
  if (detail.description) rows.push([t("tx.form.description"), detail.description]);
  if (detail.memo) rows.push([t("tx.form.memo"), detail.memo]);
  return (
    <div className="grid gap-4">
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
        {rows.map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="min-w-0">{value}</dd>
          </div>
        ))}
      </dl>
      {plan && <InstallmentSchedule schedule={plan.schedule} total={plan.total} interest={plan.interest} />}
      {note && <p className="text-muted-foreground text-sm">{note}</p>}
    </div>
  );
}
