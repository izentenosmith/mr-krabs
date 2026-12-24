import { useEffect, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  api,
  type ReceivableDto,
  type ReimbursementInput,
  type SettleBalanceDto,
  type SettlementInput,
} from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { accountsListQuery } from "@/features/accounts/queries";
import { usePeople } from "@/features/shell/bootstrap";
import { refreshAfterTxWrite } from "@/features/transactions/refresh";
import { isNotImplemented } from "@/lib/api-errors";
import { today } from "@/lib/period";

import { focusKey, groupFocusOrder, groupKey, livePersonal } from "./model";
import { PaymentDialog, type PaymentPrefill } from "./PaymentDialog";
import { ReimbursementDialog } from "./ReimbursementDialog";
import { BalancesList, EntriesByCurrency, OneMemberInvite, ReceivableGroups, SettleCard } from "./SettleUpCards";
import { focusFirst, useSettleFocus, type Goal } from "./useSettleFocus";

export const settleUpKey = ["settleUp"] as const;

type DialogState =
  | { type: "payment"; opener: string; prefill?: PaymentPrefill; balance?: SettleBalanceDto }
  | { type: "reimburse"; opener: string; group: ReceivableDto };

/** pages/settle-up.md: Liquidar cuentas — who owes whom, what is pending, what friends owe. */
export function SettleUpPage() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const people = usePeople();
  // Lens-independent (DEC-202 Q9): the summary and both members' accounts, whatever the lens.
  const summary = useQuery({ queryKey: settleUpKey, queryFn: () => api.settleUp.summary() });
  const accountList = useQuery(accountsListQuery("combined"));
  const accounts = accountList.data?.map((s) => s.account);
  const data = summary.data;
  const ready = !!data && !!accounts && !!people;
  const two = (people?.members.length ?? 0) > 1;
  const notAvailable = summary.isError && isNotImplemented(summary.error);
  const failed = !ready && !notAvailable && (summary.isError || accountList.isError);

  const [dialog, setDialog] = useState<DialogState | null>(null);
  const focus = useSettleFocus(data, dialog?.opener ?? null);
  const open = (next: DialogState) => {
    focus.opening();
    setDialog(next);
  };
  const afterWrite = async (goal: Goal) => {
    const landed = focus.saved(goal);
    setDialog(null);
    await Promise.all([refreshAfterTxWrite(qc), qc.invalidateQueries({ queryKey: settleUpKey })]);
    landed();
  };

  // A retry unmounts Reintentar: focus never rests on the body (R11 d).
  const [retrying, setRetrying] = useState(false);
  useEffect(() => {
    if (!retrying || summary.isFetching || accountList.isFetching) return;
    setRetrying(false);
    if (document.activeElement === document.body) focusFirst([]);
  }, [retrying, summary.isFetching, accountList.isFetching]);
  const retry = () => {
    setRetrying(true);
    void summary.refetch();
    void accountList.refetch();
  };

  const settle = (b: SettleBalanceDto) => {
    const first = (member: string | null) => (member && accounts ? livePersonal(accounts, member, b.currency)[0]?.id : undefined) ?? "";
    open({
      type: "payment",
      opener: focusKey.settle(b.currency),
      balance: b,
      prefill: { fromAccountId: first(b.debtorMemberId), toAccountId: first(b.creditorMemberId), amount: b.amount.display },
    });
  };

  const savePayment = async (input: SettlementInput) => {
    await api.settlement.create(input);
    await afterWrite({ type: "payment", currency: input.amount.currency || undefined });
  };
  const saveReimbursement = (group: ReceivableDto) => async (input: ReimbursementInput) => {
    await api.reimbursement.create(input);
    await afterWrite({ type: "reimburse", order: groupFocusOrder(data?.receivables ?? [], groupKey(group)).map(focusKey.reimburse) });
  };

  const busy = summary.isFetching && !!data;
  const loading = (
    <p aria-busy className="text-muted-foreground text-sm">
      {t("shell.loading")}
    </p>
  );
  const body = (content: () => ReactNode) => (notAvailable ? <NotAvailable /> : ready ? content() : loading);

  return (
    <section className="flex flex-col gap-6" {...focus.sectionProps}>
      <header className="flex h-11 items-center gap-3">
        <PageTitle takeLostFocus>{t("settleUp.title")}</PageTitle>
        {ready && two && (
          <div className="ml-auto">
            <Button data-settle-focus={focusKey.primary} onClick={() => open({ type: "payment", opener: focusKey.primary })}>
              {t("settleUp.recordPayment")}
            </Button>
          </div>
        )}
      </header>

      {failed ? (
        <LoadError error={summary.error ?? accountList.error} onRetry={retry} />
      ) : (
        <>
          <SettleCard title={t("settleUp.between")} busy={busy}>
            {people && !two ? (
              <OneMemberInvite />
            ) : (
              body(() => (
                <BalancesList balances={data!.balances} people={people!} accounts={accounts!} onSettle={(b) => settle(b)} />
              ))
            )}
          </SettleCard>
          {(!people || two) && (
            <SettleCard title={t("settleUp.since")} busy={busy}>
              {body(() => (
                <EntriesByCurrency balances={data!.balances} entries={data!.entries} people={people!} />
              ))}
            </SettleCard>
          )}
          <SettleCard title={t("settleUp.owed")} busy={busy}>
            {body(() => (
              <ReceivableGroups
                receivables={data!.receivables}
                people={people!}
                accounts={accounts!}
                onReimburse={(group) => open({ type: "reimburse", opener: focusKey.reimburse(group), group })}
              />
            ))}
          </SettleCard>
        </>
      )}

      {dialog?.type === "payment" && people && accounts && (
        <PaymentDialog
          people={people}
          accounts={accounts}
          prefill={dialog.prefill}
          watched={dialog.balance ? { initial: dialog.balance, current: data?.balances.find((b) => b.currency === dialog.balance!.currency) } : undefined}
          today={today()}
          onOpenChange={(o) => o || setDialog(null)}
          onSubmit={savePayment}
          onCloseAutoFocus={focus.closeFocus}
        />
      )}
      {dialog?.type === "reimburse" && people && accounts && (
        <ReimbursementDialog
          group={dialog.group}
          people={people}
          accounts={accounts}
          today={today()}
          onOpenChange={(o) => o || setDialog(null)}
          onSubmit={saveReimbursement(dialog.group)}
          onCloseAutoFocus={focus.closeFocus}
        />
      )}
    </section>
  );
}
