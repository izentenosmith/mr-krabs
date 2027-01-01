import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "@tanstack/react-router";
import { useIsMutating, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ApiError, type ImportLabelKind } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { focusPageTitle, PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { useSavingLock } from "@/components/ui/useSavingLock";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { ConfirmDialog } from "@/features/recurring/ConfirmDialog";
import { useRuleData } from "@/features/rules/queries";
import { useRowFocus } from "@/features/rules/RowList";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";
import { focusPressed } from "@/lib/focusPressed";

import { useLockedWhileRunning, useRunningImport, workbookPath } from "../ImportProvider";
import { inLine } from "../inLine";
import { ownerOnlyText } from "../ownerOnly";
import "../history";
import { rowChangesKey, workbookQuery } from "../queries";
import { ProgressBlock, StepAnnouncer } from "../ProgressBlock";
import { RetryArea } from "../RetryArea";
import { StaleNote } from "../review/StaleNote";
import { useLeaveWhenGone } from "../review/useIsGone";
import { AlreadyOpenNote, DiscardReview, LockedItem, ReviewMenu } from "../ReviewParts";
import { useOpenReview } from "../useOpenReview";
import { BalancesCard } from "./BalancesCard";
import { DefaultAccountDialog } from "./DefaultAccountDialog";
import { archivedOf, type BookChange, labelKey, labelNames, losesChoices, rowAccounts } from "./labels";
import { LabelsCard } from "./LabelsCard";
import { MonthsCard } from "./MonthsCard";
import { useBookChanges } from "./useBookChanges";
import { WorkbookDialog } from "./WorkbookDialog";

const CARDS = ["rows", "months", "balances"] as const;

/** `/import/{batchId}/workbook`: what each row of the household workbook is, before its review (pages/importar-planilla.md). */
export function WorkbookPage({ batchId }: { batchId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const id = useId();
  const months = usePeriodNames();
  const running = useRunningImport();
  const lock = useLockedWhileRunning();
  const { review, batch: kept, isGone, discard, hasEnded } = useOpenReview(batchId);
  const book = useQuery(workbookQuery(batchId));
  useLeaveWhenGone(batchId, book.error);
  const { accounts, categories, names, queries: lists } = useRuleData();
  const changes = useBookChanges(batchId, book.data);
  const { shown, busy } = changes;
  const batch = shown?.batch ?? kept;
  // An address with the id of a statement's review.
  const isStatement = kept?.kind === "statement";
  useEffect(() => {
    if (isStatement) void navigate({ to: "/import/$batchId", params: { batchId }, replace: true });
  }, [isStatement, batchId, navigate]);

  const menu = useRef<HTMLButtonElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const { lists: rowLists, focusRow } = useRowFocus();
  const [dialog, setDialog] = useState<"account" | "discard" | null>(null);
  /** The account's dialog closes because it was saved. */
  const hasSaved = useRef(false);
  const [asked, setAsked] = useState<{ change: BookChange; name: string; opener: Element | null } | null>(null);
  const [isPreparing, setPreparing] = useState(false);
  const [failure, setFailure] = useState<ApiError | null>(null);

  const queries = [book, ...lists];
  const failed = queries.filter((q) => q.isError && q.data === undefined);
  const isMissing = failed.some((q) => isNotImplemented(q.error));
  const ready = queries.every((q) => q.data !== undefined) ? shown : undefined;
  const stale = queries.filter((q) => q.isError && q.data !== undefined);

  const isOwn = running.batchId === batchId && running.shown !== null;
  const isRefreshing = queries.some((q) => q.isFetching);
  // From the review, straight to what was archived or deleted since; from anywhere else the title keeps focus.
  const [isFromReview] = useState(useLocation({ select: (l) => l.state.isFromReview === true }));
  const hasArrived = useRef(false);
  const [isArchivedFirst, setArchivedFirst] = useState(isFromReview);
  useEffect(() => {
    if (!ready || isOwn || hasArrived.current) return; // its rows are not on screen while it runs
    if (isFromReview && isRefreshing) return; // what the app kept may be from before it was archived
    hasArrived.current = true;
    // Coming back to this entry later isn't arriving from the review.
    if (isFromReview) void navigate({ to: ".", replace: true, resetScroll: false, state: (state) => ({ ...state, isFromReview: undefined }) });
    const active = document.activeElement;
    if (!isFromReview || (active !== document.body && !active?.hasAttribute("data-page-title"))) return;
    const lost = ready.labels.find((l) => archivedOf(l, names) !== null) ?? ready.labels.find((l) => l.isMissing);
    if (lost) focusRow(labelKey(lost));
  }, [ready, isOwn, isRefreshing, isFromReview, names, focusRow, navigate]);

  const isChoosing = useIsMutating({ mutationKey: rowChangesKey(batchId) }) > 0;
  // At once here, and from what is being saved for who comes back.
  const isWaiting = isPreparing || changes.isWaiting;
  const cardsLock = useSavingLock<HTMLDivElement>(isWaiting);
  const menuLock = useSavingLock<HTMLDivElement>(isWaiting);
  const change = (next: BookChange) => {
    if (lock.locked || isWaiting || !ready) return;
    setFailure(null);
    if (!(ready.batch.hasChoices || isChoosing) || !losesChoices(ready, next)) return void changes.change(next);
    const name = next.of === "month" ? months.monthOnly(next.period) : labelNames(t, ready.labels).get(next.label)!;
    setAsked({ change: next, name, opener: document.activeElement });
  };

  const missing = ready?.missingCount ?? 0;
  const isStopped = !ready || lock.locked || isWaiting || missing > 0;
  const goOn = async () => {
    if (!ready || lock.locked || isWaiting) return;
    focusPressed(primary.current!);
    const active = document.activeElement;
    setPreparing(true);
    setArchivedFirst(false);
    setFailure(null);
    try {
      // A change on its way may be refused, or decide what is missing.
      const now = await changes.settled();
      if (!now || !changes.isHere.current) return;
      if (now.missingCount > 0) {
        if (![active, primary.current, document.body].includes(document.activeElement)) return; // the user went on (R10)
        const left = new Set(now.labels.filter((l) => l.isMissing).map(labelKey));
        const first = [...rowLists.current].flatMap((list) => list.ids).find((row) => left.has(row));
        if (first !== undefined) focusRow(first);
        return;
      }
      await changes.save({ isPrepared: true });
      if (changes.isHere.current) await navigate({ to: "/import/$batchId", params: { batchId } }); // locked until the review is here
    } catch (raw) {
      const error = await changes.explain(raw);
      // A row was left without a target meanwhile: the page, read again, says how many.
      if (error && !error.fields?.isPrepared) setFailure(error);
    } finally {
      setPreparing(false);
    }
  };

  const account = accounts.find((a) => a.id === batch?.accountId);
  // Its months say it too, when this Mac doesn't have the default account any more.
  const currency = account?.currency ?? ready?.months[0]?.rowsTotal.currency;
  const offered = rowAccounts(accounts, currency);
  const reasons = [lock["aria-describedby"], missing > 0 && `${id}-missing`, !ready && `${id}-waits`];
  const cards = () => {
    if (isOwn) return <ProgressBlock progress={running.shown!} fileName={batch?.fileName} onCancel={running.cancel} />;
    if (isGone || isStatement) return null;
    if (isMissing)
      return (
        <div id={`${id}-waits`}>
          <NotAvailable className="justify-center rounded-lg border p-8" />
        </div>
      );
    if (failed[0])
      return (
        <div id={`${id}-waits`}>
          <LoadError error={failed[0].error} onRetry={() => failed.forEach((q) => void q.refetch())} />
        </div>
      );
    if (!ready)
      return CARDS.map((card, at) => (
        <Section key={card} title={t(`import.workbook.${card}.title`)}>
          <Card aria-busy className="gap-0 rounded-lg p-1 shadow-none">
            <p id={at === 0 ? `${id}-waits` : undefined} className="text-muted-foreground p-3 text-sm">
              {t("shell.loading")}
            </p>
          </Card>
        </Section>
      ));
    return (
      <div ref={cardsLock.ref} {...cardsLock.handlers} className="contents">
        <Section title={t("import.workbook.rows.title")}>
          <LabelsCard
            book={ready}
            changes={changes}
            names={names}
            categories={categories}
            accounts={offered}
            lock={lock}
            lists={rowLists}
            isArchivedFirst={isArchivedFirst}
            onChange={(label, field, value) =>
              // A category is of one kind: another kind leaves it without one.
              change({ of: "label", label, field, patch: field === "kind" ? { kind: value as ImportLabelKind, categoryId: null } : { [field]: value } })
            }
            // Another import may have started since the dialog opened.
            onCreated={(label, categoryId) => running.afterRunning(() => changes.change({ of: "label", label, field: "categoryId", patch: { categoryId } }))}
          />
        </Section>
        <Section title={t("import.workbook.months.title")}>
          <MonthsCard months={ready.months} changes={changes} lock={lock} onChange={(period, isIncluded) => change({ of: "month", period, isIncluded })} />
        </Section>
        <Section title={t("import.workbook.balances.title")}>
          <BalancesCard balances={ready.balances} names={names} isBusy={busy.size > 0 || book.isFetching} />
        </Section>
      </div>
    );
  };

  const closedDefault = (!account || account.ownerOnly) && ownerOnlyText(t, "default", account?.name);
  return (
    <section className="flex flex-col gap-4">
      <header className="flex min-h-11 items-center gap-2">
        <PageTitle takeLostFocus>{t("import.workbook.pageTitle", { year: batch?.year ?? "" }).trim()}</PageTitle>
        <div className="ml-auto flex items-center gap-2">
          {batch && !isGone && (
            <div ref={menuLock.ref} {...menuLock.handlers} className="contents">
              <ReviewMenu button={menu}>
                <LockedItem onSelect={() => setDialog("account")}>{t("import.workbook.changeAccount")}</LockedItem>
                <LockedItem onSelect={() => running.changeBook(batch, { asksYear: false })}>{t("import.workbook.changeHeadings")}</LockedItem>
                <LockedItem onSelect={() => running.changeBook(batch, { asksYear: true })}>{t("import.workbook.changeYear")}</LockedItem>
                <LockedItem destructive onSelect={() => setDialog("discard")}>
                  {t("import.discard.menu")}
                </LockedItem>
              </ReviewMenu>
            </div>
          )}
          {/* Not a `LockedButton`: while rows are missing, a press goes to the first. */}
          <Button ref={primary} aria-disabled={isStopped || undefined} aria-busy={isWaiting || undefined} aria-describedby={reasons.filter(Boolean).join(" ") || undefined} onClick={() => void goOn()}>
            {t("import.workbook.review")}
          </Button>
        </div>
      </header>
      {batch && (
        <div className="text-muted-foreground -mt-2 flex items-start justify-between gap-4 text-sm">
          <p className="min-w-0 break-words">{batch.fileName}</p>
          {missing > 0 && (
            <p id={`${id}-missing`} className="text-foreground shrink-0">
              {t("import.workbook.missing", { count: missing })}
            </p>
          )}
        </div>
      )}
      <StepAnnouncer step={isOwn ? running.shown?.step : undefined} />
      <AlreadyOpenNote batchId={batchId} />
      {ready && closedDefault && <ErrorAlert>{closedDefault}</ErrorAlert>}
      {account?.isArchived && !account.ownerOnly && ready && <ErrorAlert>{t("import.workbook.archivedDefault", { account: inLine(account.name) })}</ErrorAlert>}
      {failure && <ErrorAlert>{t(answerCopyKey(failure))}</ErrorAlert>}
      <StaleNote queries={stale} id={`${id}-stale`} primary={primary} />
      <RetryArea isBusy={isRefreshing || review.isFetching} primary={primary}>
        {cards()}
      </RetryArea>

      {asked && (
        <ConfirmDialog
          role="alertdialog"
          title={t("import.workbook.redo.title", { name: asked.name })}
          body={t("import.workbook.redo.body")}
          cancelLabel={t("import.cancel")}
          submitLabel={t("import.workbook.redo.submit")}
          lock={lock}
          onCancel={() => setAsked(null)}
          onConfirm={async () => {
            void changes.change(asked.change);
            setAsked(null);
          }}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (asked.opener instanceof HTMLElement) asked.opener.focus();
          }}
        />
      )}
      {dialog === "account" && batch && (
        <DefaultAccountDialog
          accountId={batch.accountId ?? ""}
          currency={currency}
          warns={batch.hasChoices || isChoosing}
          onCancel={() => setDialog(null)}
          onSave={async (accountId) => {
            try {
              await changes.save({ accountId });
            } catch (raw) {
              if (!changes.isHere.current) void changes.explain(raw); // the dialog that would say it is gone
              throw raw;
            }
            hasSaved.current = true;
            setDialog(null);
          }}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (hasSaved.current) focusPageTitle();
            else menu.current?.focus();
            hasSaved.current = false;
          }}
        />
      )}
      {dialog === "discard" && <DiscardReview
          discard={async () => {
            await changes.settled(); // what is on its way would find no review
            await discard();
          }}
          hasEnded={hasEnded} menu={menu} onClose={() => setDialog(null)} />}
      <WorkbookDialog home={workbookPath(batchId)} onCancelled={() => menu.current?.focus()} />
    </section>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-base font-semibold">{title}</h2>
      {children}
    </section>
  );
}
