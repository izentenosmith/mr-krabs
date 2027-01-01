import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { api, ApiError, type CardPlanDto, type NewTxInput, type TxDetailDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { LoadError } from "@/components/LoadError";
import { MemberDot } from "@/components/MemberDot";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { AccountDialogContainer } from "@/features/accounts/AccountDialogContainer";
import { accountsKey } from "@/features/accounts/queries";
import { categoryName as nameIn } from "@/features/transactions/categoryOptions";
import { refreshAfterTxWrite, rereadTx } from "@/features/transactions/refresh";
import { TxDialog } from "@/features/transactions/TxDialog";
import { useTxDelete } from "@/features/transactions/useTxDelete";
import { treeQuery, useTxDialogData } from "@/features/transactions/useTxDialogData";
import { isNotImplemented } from "@/lib/api-errors";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";
import { takeTitleFocusRequest } from "@/lib/page-focus";
import { today } from "@/lib/period";
import { cn } from "@/lib/utils";

import { CardTiles, PlansCard, UsdSection } from "./CardSummaryView";

/** Frames to wait for a scrolled-in plan's row to render before giving up on it. */
const REVEAL_FRAMES = 10;

/** Codes that mean this id is not (or no longer) a card the page can show (cards.md States). */
const gone = (error: unknown) => {
  const code = ApiError.from(error).code;
  return code === "NOT_FOUND" || code === "VALIDATION";
};

type Dialog =
  | null
  | { kind: "editCard" }
  | { kind: "purchase" }
  | { kind: "view"; detail: TxDetailDto };

/** `/cards/{accountId}`: a credit card's tiles, USD section and pending installments (cards.md). */
export function CardPage({ accountId }: { accountId: string }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const dialogData = useTxDialogData();

  const detail = useQuery({
    queryKey: [...accountsKey, "detail", accountId],
    queryFn: () => api.account.get(accountId),
  });
  const summary = useQuery({
    queryKey: ["card", "summary", accountId],
    queryFn: () => api.card.summary({ accountId }),
  });

  const account = detail.data?.account;
  // A personal card says whose it is, once there are two members (cards.md "M3").
  const members = dialogData.household.status === "ready" ? dialogData.household.members : [];
  const owner = account?.scope === "personal" && members.length > 1 ? members.find((m) => m.id === account.ownerMemberId) : undefined;
  const isGone =
    (detail.isError && gone(detail.error)) ||
    (account !== undefined && (account.kind !== "credit_card" || account.isArchived)) ||
    (summary.isError && gone(summary.error));

  // Focus after a dialog's success (DEC-112; cards.md Focus): the target once the refetched
  // summary shows it, else the next / previous plan, else the page's fallback (R10, R11).
  const title = useRef<HTMLHeadingElement>(null);
  // A content link (Resumen's Próximos) lands here on the title (R13).
  useEffect(() => {
    if (takeTitleFocusRequest()) title.current?.focus();
  }, []);
  const editButton = useRef<HTMLButtonElement>(null);
  const newButton = useRef<HTMLButtonElement>(null);
  const plansBox = useRef<HTMLDivElement>(null);
  const plans = useMemo(() => summary.data?.plans ?? [], [summary.data]);
  const planIds = useMemo(() => plans.map((p) => p.entryId), [plans]);
  // Past 50 plans a listed plan may be outside the window: it is scrolled in, then focused.
  const revealPlan = useRef<(index: number) => boolean>(null);
  const focusAfter = useFocusAfterRefetch(planIds, summary.dataUpdatedAt, (id) => {
    const find = () => plansBox.current?.querySelector<HTMLElement>(`[data-plan-id="${CSS.escape(id)}"]`);
    const el = find();
    if (el) {
      el.focus();
      return true;
    }
    const at = planIds.indexOf(id);
    if (at < 0 || !revealPlan.current?.(at)) return false;
    const attempt = (left: number) => {
      const shown = find();
      if (shown) shown.focus();
      else if (left > 0) requestAnimationFrame(() => attempt(left - 1));
      else focusNew();
    };
    requestAnimationFrame(() => attempt(REVEAL_FRAMES));
    return true;
  });
  // With the controls hidden (the card is gone) the page title takes focus (R11 d).
  const focusNew = () => (newButton.current ?? title.current)?.focus();
  const focusEdit = () => (editButton.current ?? title.current)?.focus();

  const [dialog, setDialog] = useState<Dialog>(null);
  // The card went away while the page showed it (an edit to a non-card, an archive, the other
  // device): its controls unmount, and focus left on the body goes to the title (R11 d) — also
  // when a dialog open at that moment closes, its opener gone with the controls.
  const wasLive = useRef(false);
  useEffect(() => {
    if (account && !isGone) wasLive.current = true;
  }, [account, isGone]);
  useEffect(() => {
    if (!isGone || !wasLive.current) return;
    const timer = setTimeout(() => {
      const active = document.activeElement;
      if (!active || active === document.body || !active.isConnected) title.current?.focus();
    }, 0);
    return () => clearTimeout(timer);
  }, [isGone, dialog]);
  // Every open, close and "Ver compra" counts; a detail answering for an older one is dropped (R9).
  const latest = useRef(0);
  const open = (next: Exclude<Dialog, null>) => {
    latest.current++;
    focusAfter.opened();
    setDialog(next);
  };
  const close = () => {
    latest.current++;
    focusAfter.closed(); // back to the opener (R11 b); a success then moves on (DEC-112)
    setDialog(null);
  };
  const refresh = () => refreshAfterTxWrite(qc);
  const txDelete = useTxDelete();
  const { toastReadError } = txDelete;

  const view = async (plan: CardPlanDto) => {
    const mine = ++latest.current;
    focusAfter.opened();
    try {
      const [tx] = await Promise.all([
        qc.fetchQuery({ queryKey: ["tx", "detail", plan.entryId], queryFn: () => api.tx.get(plan.entryId) }),
        qc.ensureQueryData(treeQuery("expense")).catch(() => undefined),
      ]);
      if (latest.current === mine) setDialog({ kind: "view", detail: tx });
    } catch (raw) {
      if (latest.current === mine) toastReadError(raw);
    }
  };

  const savePurchase = async (input: NewTxInput) => {
    const saved = await api.tx.create(input);
    focusAfter.arm(saved.id, focusNew);
    close();
    void refresh();
  };

  const remove = (detail: TxDetailDto) =>
    txDelete.remove(detail, () => {
      focusAfter.arm(detail.id, focusNew);
      close();
    });

  // By id from the whole tree, archived categories included, as Transacciones names them.
  const categoryName = (id: string) => nameIn(dialogData.trees.expense.data ?? [], id);
  const linkedName = dialogData.accountOptions.find((a) => a.id === summary.data?.linked?.accountId)?.name ?? "";
  const refetching = summary.isFetching && !summary.isPending;

  return (
    <section className="flex flex-col gap-6">
      <header {...CUT_ROW} className="flex min-h-11 flex-wrap items-center gap-3">
        {/* Takes the room the controls leave: long names are cut, the owner's first, and never make them wrap. */}
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-baseline gap-2">
            <PageTitle ref={title} className={cn("shrink-0", owner ? "max-w-[calc(100%-4rem)]" : "max-w-full")}>
              <CutText className="block">{account?.name ?? t("accounts.card.section")}</CutText>
            </PageTitle>
            {owner && (
              <span className="text-muted-foreground flex min-w-0 items-baseline gap-1.5 text-sm">
                <MemberDot color={owner.color} />
                <CutText>{owner.displayName}</CutText>
              </span>
            )}
          </div>
          {account && (account.institution || account.numberMask) && (
            <p className="text-muted-foreground text-sm">
              {[account.institution, account.numberMask && `••${account.numberMask}`].filter(Boolean).join(" · ")}
            </p>
          )}
        </div>
        {!isGone && (
          <div className="ml-auto flex items-center gap-2">
            <Button variant="outline" asChild>
              <Link to="/transactions" search={{ accountId }}>
                {t("cards.seeTransactions")}
              </Link>
            </Button>
            <Button ref={editButton} variant="outline" onClick={() => open({ kind: "editCard" })}>
              {t("cards.editCard")}
            </Button>
            <Button ref={newButton} onClick={() => open({ kind: "purchase" })}>
              <Plus aria-hidden />
              {t("cards.newInstallmentPurchase")}
            </Button>
          </div>
        )}
      </header>

      {isGone ? (
        <div className="flex flex-col items-start gap-3">
          <p className="text-sm">{t("cards.gone")}</p>
          <Button variant="outline" onClick={() => void navigate({ to: "/" })}>
            {t("cards.goHome")}
          </Button>
        </div>
      ) : detail.isError && !detail.data ? (
        // A first load that failed; a failed refetch keeps what is shown (R9). One retry asks both.
        <LoadError focusTitle
          error={detail.error}
          onRetry={() => {
            void detail.refetch();
            if (summary.isError) void summary.refetch();
          }}
        />
      ) : summary.isPending ? (
        <p className="text-muted-foreground text-sm" aria-busy>
          {t("shell.loading")}
        </p>
      ) : summary.isError && !summary.data ? (
        isNotImplemented(summary.error) ? (
          <NotAvailable />
        ) : (
          <LoadError focusTitle error={summary.error} onRetry={() => void summary.refetch()} />
        )
      ) : (
        <>
          <CardTiles summary={summary.data} busy={refetching} onEditCard={() => open({ kind: "editCard" })} />
          <UsdSection summary={summary.data} name={linkedName} busy={refetching} />
          <PlansCard
            plans={plans}
            categoryName={categoryName}
            busy={refetching}
            onView={(plan) => void view(plan)}
            planRef={plansBox}
            reveal={revealPlan}
          />
        </>
      )}

      {dialog?.kind === "editCard" && (
        <AccountDialogContainer
          editing={{ mode: "edit", id: accountId }}
          onClose={close}
          onSaved={() => focusAfter.arm(undefined, focusEdit)}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
      {(dialog?.kind === "purchase" || dialog?.kind === "view") && (
        <TxDialog
          open
          mode={dialog.kind === "view" ? "edit" : "create"}
          initial={dialog.kind === "view" ? dialog.detail : undefined}
          preset={dialog.kind === "purchase" ? { date: today(), type: "installment_purchase", accountId } : undefined}
          accounts={dialogData.accountOptions}
          categories={dialogData.categories}
          budgetMode={dialogData.budgetMode}
          household={dialogData.household}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
          onOpenChange={(isOpen) => !isOpen && close()}
          onSubmit={savePurchase}
          reread={dialog.kind === "view" ? () => rereadTx(qc, dialog.detail.id) : undefined}
          onDelete={dialog.kind === "view" ? () => remove(dialog.detail) : undefined}
          categoryName={categoryName}
        />
      )}
    </section>
  );
}
