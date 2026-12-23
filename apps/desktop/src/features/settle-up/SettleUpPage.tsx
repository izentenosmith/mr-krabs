import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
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
import { PageTitle, focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { accountsListQuery } from "@/features/accounts/queries";
import { usePeople } from "@/features/shell/bootstrap";
import { refreshAfterTxWrite } from "@/features/transactions/refresh";
import { isNotImplemented } from "@/lib/api-errors";
import { today } from "@/lib/period";

import { focusKey, groupFocusOrder, groupKey, isEven, livePersonal } from "./model";
import { PaymentDialog, type PaymentPrefill } from "./PaymentDialog";
import { ReimbursementDialog } from "./ReimbursementDialog";
import { BalancesList, EntriesByCurrency, OneMemberInvite, ReceivableGroups, SettleCard } from "./SettleUpCards";

export const settleUpKey = ["settleUp"] as const;

type DialogState =
  | { type: "payment"; opener: string; prefill?: PaymentPrefill; balance?: SettleBalanceDto }
  | { type: "reimburse"; opener: string; group: ReceivableDto };

/**
 * Where focus goes once the refetch after a save lands (settle-up.md Focus, R6). `landed` is set
 * by that save's own refetch, so a later dialog's close can't act on an earlier save's data.
 */
type Goal = { type: "payment"; currency: string | undefined } | { type: "reimburse"; order: string[] };
type Target = Goal & { landed: boolean };

const byKey = (key: string) => document.querySelector<HTMLElement>(`[data-settle-focus="${CSS.escape(key)}"]`);

/** Focuses the first control found among `keys`, else the primary, else the title (R11 c–d). */
function focusFirst(keys: readonly string[]) {
  for (const key of [...keys, focusKey.primary]) {
    const el = byKey(key);
    if (el) return el.focus();
  }
  focusPageTitle();
}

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
  const [target, setTarget] = useState<Target | null>(null);
  /** False from a dialog's opening until its close has rested focus (R6). */
  const [focusReturned, setFocusReturned] = useState(true);
  const resting = useRef<Element | null>(null);
  const movedAway = useRef(false);
  /** The page control focus was last on (its focus key), for a refetch that removes it (R11). */
  const lastFocus = useRef<string | null>(null);
  const shownGroups = useRef<ReceivableDto[]>([]);

  const open = (next: DialogState) => {
    setFocusReturned(false);
    setTarget(null); // a new dialog supersedes an earlier save's focus target (R5, R10)
    setDialog(next);
  };

  /** Radix gives focus back on close; the page decides where (R6, R11 b). */
  const closeFocus = (e: Event) => {
    e.preventDefault();
    const el = dialog ? byKey(dialog.opener) : null;
    if (el) el.focus();
    else focusFirst([]); // the opener is gone: the primary, else the title (R11 c–d)
    const rest = document.activeElement;
    resting.current = rest;
    movedAway.current = false;
    rest?.addEventListener("blur", () => queueMicrotask(() => (movedAway.current ||= rest.isConnected)), { once: true });
    setFocusReturned(true);
  };

  const afterWrite = async (next: Goal) => {
    const mine: Target = { ...next, landed: false };
    setDialog(null);
    setTarget(mine);
    await Promise.all([refreshAfterTxWrite(qc), qc.invalidateQueries({ queryKey: settleUpKey })]);
    setTarget((t) => (t === mine ? { ...mine, landed: true } : t));
  };

  // Once the refetch shows the result, focus moves to the target — only if it still rests where
  // the dialog put it, or that control was removed (focus fell to the body) (R10).
  useEffect(() => {
    if (!target?.landed || !focusReturned) return;
    setTarget(null);
    const active = document.activeElement;
    const rests = active === resting.current || (active === document.body && !movedAway.current);
    if (!rests) return;
    if (target.type === "payment") {
      const b = data?.balances.find((x) => x.currency === target.currency);
      focusFirst(target.currency && !isEven(b) ? [focusKey.settle(target.currency)] : []);
    } else focusFirst(target.order);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when a save's refetch lands
  }, [target, focusReturned]);

  // A refetch the user did not cause (sync, another window) removes the focused control: R11
  // with the page's targets (DEC-127 note). Only when focus was on that control.
  useLayoutEffect(() => {
    const before = shownGroups.current;
    shownGroups.current = data?.receivables ?? [];
    const key = lastFocus.current;
    if (!key || dialog || target || document.activeElement !== document.body || byKey(key)) return;
    const group = focusKey.groupOf(key);
    focusFirst(group === undefined ? [] : groupFocusOrder(before, group).map(focusKey.reimburse));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when a refetch changes the data
  }, [data]);

  const onFocus = (e: { target: EventTarget }) => {
    lastFocus.current = (e.target as HTMLElement).closest?.("[data-settle-focus]")?.getAttribute("data-settle-focus") ?? null;
  };
  // Focus that leaves for nowhere (a click on blank page area) is no longer on a control, so a
  // later refetch removing that control moves nothing (R10). A control removed while focused
  // is disconnected by then, and its key is kept for the R11 fallback.
  const onBlur = (e: { target: EventTarget; relatedTarget: EventTarget | null }) => {
    const left = e.target as Element;
    if (e.relatedTarget) return;
    queueMicrotask(() => {
      if (left.isConnected && document.activeElement === document.body) lastFocus.current = null;
    });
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
    <section className="flex flex-col gap-6" onFocus={onFocus} onBlur={onBlur}>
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
          onCloseAutoFocus={closeFocus}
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
          onCloseAutoFocus={closeFocus}
        />
      )}
    </section>
  );
}
