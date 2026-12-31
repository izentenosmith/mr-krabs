import { useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "@tanstack/react-router";
import { useIsMutating, useQuery, useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type ImportAskedAgainDto, type ImportBatchDto, type ImportFilter, type ImportRowDto, type ImportRowPatch, type ImportRowSelection, type RuleSaveDto, type SplitInput } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { focusPageTitle } from "@/components/PageTitle";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { isNegative } from "@/components/report/ReportAmount";
import { rulesQuery, useRuleData } from "@/features/rules/queries";
import { ruleStartOf, type RuleStart } from "@/features/rules/ruleForm";
import { SaveRuleDialog } from "@/features/rules/SaveRuleDialog";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";
import { focusPressed } from "@/lib/focusPressed";

import { commitRefusalText, useRunningImport, type CommitRefusal } from "../ImportProvider";
import { ProgressBlock } from "../ProgressBlock";
import { bookChangesKey, bookRereadKey, workbookQuery } from "../queries";
import { QueryNote } from "../QueryNote";
import { RetryArea } from "../RetryArea";
import { AccountDialog } from "./AccountDialog";
import { CategoryDialog } from "./CategoryDialog";
import { Filters, SelectionBar } from "./FilterBar";
import { focusGuard, isFocusFree } from "./focusGuard";
import { archivedNotice, Notices } from "./Notices";
import { PrimaryButton } from "./PrimaryButton";
import { nextUnresolved, refreshReview, unknownQuery } from "./queries";
import { ReviewTable, type ReviewTableHandle, type RowAction, type Target } from "./ReviewTable";
import { RowDialog } from "./RowDialog";
import { countSelected, everything, hasAll, isSelected, lessSent, picked, sent, toggle, without, type Selection } from "./selection";
import { ShareDialog } from "./ShareDialog";
import { StaleNote } from "./StaleNote";
import { SummaryLine } from "./SummaryLine";
import { UnknownPanel } from "./UnknownPanel";
import { useIsGone, useLeaveWhenGone } from "./useIsGone";
import { useReviewRows } from "./useReviewRows";
import { useRowChanges } from "./useRowChanges";
import { useRowWords } from "./words";

const only = (row: ImportRowDto): ImportRowSelection => ({ type: "ids", ids: [row.id] });

type OpenDialog = { type: "row"; row: ImportRowDto; isNext: boolean; asked?: ImportAskedAgainDto } | { type: "rule"; start: RuleStart } | { type: "share"; rows: ImportRowDto[]; selected: ImportRowSelection; isFromMenu?: boolean } | { type: "category" } | { type: "account"; accountId: string; refusal?: ApiError };

/**
 * One review, loaded and still open: everything under its title (pages/importar.md). Its
 * primary goes in the page's header, which is there before the review is: `primarySlot`. `review` read it.
 */
export function Review({ batch, review, filter, primarySlot, isCovered }: { batch: ImportBatchDto; review: UseQueryResult<ImportBatchDto>; filter: ImportFilter; primarySlot: HTMLElement; /** A dialog of the page is open over it. */ isCovered: boolean }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const id = useId();
  const batchId = batch.id;
  const running = useRunningImport();
  const { accounts, names, queries } = useRuleData();
  const accountList = queries[0]!;
  const words = useRowWords(names, batch);
  const isWorkbook = batch.kind === "workbook";
  const account = accounts.find((a) => a.id === batch.accountId);

  const total = batch.counts[filter];
  const { query, rows, missing, need, readUntil } = useReviewRows(batchId, filter, total);
  const isGone = useIsGone(batchId);
  useLeaveWhenGone(batchId, query.error);

  const [ticked, setSelection] = useState<Selection>(() => picked(filter));
  // One made in another filter is of rows that aren't here.
  const selection = ticked.filter === filter ? ticked : picked(filter);
  const selected = countSelected(selection, total, rows);
  const selectionNow = useRef(selection);
  selectionNow.current = selection;
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const [refusal, setRefusal] = useState<CommitRefusal | null>(null);

  const table = useRef<ReviewTableHandle>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const change = useRef<HTMLButtonElement>(null);
  const seeArchived = useRef<HTMLButtonElement>(null);
  const setCategory = useRef<HTMLButtonElement>(null);
  const shareButton = useRef<HTMLButtonElement>(null);
  const filters = useRef<HTMLDivElement>(null);
  const focusFilters = () => filters.current?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"], [data-clear]')?.focus();
  const focusPrimary = () => {
    if (primary.current?.getAttribute("aria-disabled") === "true") focusFilters();
    else primary.current?.focus();
  };

  const hasChanged = useRef(false);
  const { isSaving, lock, whileRunning, ...changes } = useRowChanges(batchId, () => {
    setRefusal(null);
    hasChanged.current = true;
  });

  const show = (next: ImportFilter) => {
    if (next !== filter) void navigate({ to: "/import/$batchId", params: { batchId }, search: { filter: next }, replace: true });
  };
  /** A row to focus once the table that shows it is there, if focus is still free to go (`mayMove`). */
  const [awaited, setAwaited] = useState<{ target: Target; filter: ImportFilter; mayMove?: () => boolean } | null>(null);
  /** Shows a filter and goes to the first of these rows there, loaded or not. */
  const goTo = (rowIds: string[], next: ImportFilter, mayMove: () => boolean) => {
    show(next);
    setAwaited({ target: { ids: rowIds, isAwaited: true }, filter: next, mayMove });
  };
  // The table comes with its rows, on a render of its own.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!awaited || awaited.filter !== filter || !table.current) return;
    setAwaited(null);
    if (awaited.mayMove?.() !== false) table.current.focus(awaited.target);
  });

  // Rows that left the filter are no longer picked: nothing acts on what isn't there.
  const seen = useRef({ filter, ids: [] as string[] });
  useEffect(() => {
    const before = seen.current;
    const ids = rows.map((r) => r.id);
    seen.current = { filter, ids };
    if (before.filter !== filter) {
      // What was meant for another filter isn't there when the user goes back to it.
      setSelection((s) => (s.filter === filter ? s : picked(filter)));
      setAwaited((a) => (a?.filter === filter ? a : null));
      return;
    }
    const now = new Set(ids);
    setSelection((s) => without(s, before.ids.filter((row) => !now.has(row))));
  }, [rows, filter]);

  const bookChanges = useIsMutating({ mutationKey: bookChangesKey(batchId) });
  const bookRereads = useIsMutating({ mutationKey: bookRereadKey(batchId) });
  const isBookChanging = bookChanges + bookRereads > 0;
  // A change that leaves the filter empty takes the row, and the table, that had focus: also one made on the workbook's page.
  useEffect(() => {
    if (isBookChanging) hasChanged.current = true;
    if (!hasChanged.current || query.isFetching) return;
    hasChanged.current = false;
    if (rows.length === 0 && document.activeElement === document.body && !dialog) focusPrimary();
  });

  /** What was done and, when some couldn't be, how many stayed. */
  const tell = (done: string, more?: string | false | 0 | null) => toast(more ? `${done} ${more}` : done);
  const stayed = (count: number) => count > 0 && t("import.review.stayed", { count });
  const failedToast = (raw: unknown) => (isNotImplemented(raw) ? notAvailableToast(t) : toast.error(t(answerCopyKey(raw))));
  const failedToRead = async (raw: unknown) => {
    if (!(await isGone(raw))) failedToast(raw);
  };

  const returnTo = useRef<Target | null>(null);
  /** The row, else the one that takes its place when the filter lets it go. One that isn't here was opened from another: that one. */
  const near = (row: string): Target => {
    const order = seen.current.ids;
    const at = order.indexOf(row);
    if (at < 0) return returnTo.current ?? { ids: [row] };
    return { ids: [...order.slice(at), ...order.slice(0, at).reverse()] };
  };
  const isDialogOpen = useRef(false);
  isDialogOpen.current = dialog !== null || isCovered;
  /** What an answer opens, unless the user opened something else meanwhile: that one keeps its focus. */
  const openLate = (back: Target, next: OpenDialog) => {
    if (isDialogOpen.current) return;
    returnTo.current = back;
    setDialog(next);
  };
  const openRow = (row: ImportRowDto) => {
    returnTo.current = near(row.id);
    setDialog({ type: "row", row, isNext: false });
  };
  const saveRow = async (row: ImportRowDto, patch: ImportRowPatch, goesOn: boolean) => {
    const back = near(row.id);
    const answer = Object.keys(patch).length > 0 ? await changes.update(only(row), patch) : undefined;
    if (answer === null) return;
    returnTo.current = back;
    const asked = answer?.askedAgain.find((a) => a.row.id === row.id);
    if (asked) return setDialog({ type: "row", row: asked.row, isNext: false, asked });
    const next = goesOn ? await nextUnresolved(batchId, row.line).catch(failedToRead) : undefined;
    if (next && typeof next === "object" && next.id !== row.id) {
      returnTo.current = near(next.id);
      setDialog({ type: "row", row: next, isNext: true });
    } else setDialog(null);
  };
  const createRule = async (row: ImportRowDto) => {
    const back = near(row.id);
    const proposal = await api.rule.propose({ type: "row", rowId: row.id }).catch(failedToRead);
    if (!proposal) return;
    openLate(back, { type: "rule", start: ruleStartOf(proposal) });
  };
  const ruleSaved = ({ reviewRowsChanged: count }: RuleSaveDto) => {
    tell(t("rules.created"), count && t("import.review.ruleUsed", { count }));
    void changes.changed();
    void qc.invalidateQueries({ queryKey: rulesQuery.queryKey });
    setDialog(null);
  };
  const act = async (row: ImportRowDto, action: RowAction) => {
    if (action === "rule") return createRule(row);
    if (action === "share") return openLate(near(row.id), { type: "share", rows: [row], selected: only(row), isFromMenu: true });
    const back = near(row.id);
    const mayMove = focusGuard(`[data-treegrid-row="${row.id}"]`, '[role="menu"]');
    const patch: ImportRowPatch =
      action === "turn" ? { direction: isNegative(row.amount!) ? "credit" : "charge" } : { choice: { type: action === "omit" ? "skip" : "restore" } };
    try {
      const answer = action === "ignore" ? await changes.ignoreSuggestion(row) : await changes.update(only(row), patch);
      if (!answer) return;
      // Turned, it started again: its dialog says what that lost.
      const asked = answer.askedAgain.find((a) => a.row.id === row.id);
      if (asked) return openLate(back, { type: "row", row: asked.row, isNext: false, asked });
      if (seen.current.filter === filter) setAwaited({ target: back, filter, mayMove });
    } catch (raw) {
      failedToast(raw);
    }
  };

  const endSelection = (done: Selection, mayMove: () => boolean) => {
    setSelection((now) => lessSent(now, done));
    if (!mayMove()) return;
    if (table.current) table.current.focusLast();
    else focusPrimary();
  };
  const omitSelected = async () => {
    const mayMove = focusGuard("[data-selection-bar]");
    try {
      const answer = await changes.update(sent(selection), { choice: { type: "skip" } });
      if (!answer) return;
      tell(t("import.review.omitted", { count: answer.changed }), stayed(answer.skipped));
      endSelection(selection, mayMove);
    } catch (raw) {
      failedToast(raw);
    }
  };
  const categorise = async (categoryId: string) => {
    const answer = await changes.update(sent(selection), { categoryId });
    if (!answer) return;
    if (answer.changed === 0) tell(t("import.review.categorySetNone"));
    else tell(t("import.review.categorySet", { count: answer.changed }), stayed(answer.skipped));
    setSelection(picked(filter));
    setDialog(null);
  };

  /** Who paid, who can take part and what can be stopped depend on every row picked, loaded or not. */
  const openShare = async () => {
    const hasMovedOn = () => isDialogOpen.current || selectionNow.current !== selection;
    try {
      const read = await readUntil((soFar) => hasMovedOn() || hasAll(selection, soFar));
      if (hasMovedOn()) return;
      const chosen = read.filter((r) => isSelected(selection, r.id));
      setDialog({ type: "share", rows: chosen, selected: chosen.length === 1 ? only(chosen[0]!) : sent(selection) });
    } catch (raw) {
      if (!hasMovedOn()) await failedToRead(raw);
    }
  };
  /** Read again, a row may have been shared or stopped since the dialog opened. */
  const loaded = useMemo(() => new Map(rows.map((r) => [r.id, r])), [rows]);
  const share = async ({ selected, isFromMenu }: Extract<OpenDialog, { type: "share" }>, split: SplitInput | null, isUsual?: boolean) => {
    const answer = await changes.share(selected, split, isUsual);
    if (!answer) return;
    const { changed, skipped } = answer;
    if (split && changed === 0) tell(t("import.review.sharedNone"));
    else if (split) tell(t("import.review.sharedCount", { count: changed }), skipped > 0 && t("import.review.sharedStayed", { count: skipped }));
    if (!isFromMenu) setSelection(picked(filter));
    setDialog(null);
  };

  const archived = batch.warnings.filter((w) => w.code === "account_archived").flatMap((w) => w.accountIds);
  const isArchived = archived.length > 0;
  /** To the way out of an archived account: another one for the review, or its transfers. */
  const focusArchived = () => (archived.includes(batch.accountId ?? "") ? change : seeArchived).current?.focus();
  const goToUnresolved = async () => {
    const mayMove = focusGuard();
    const isPending = (r: ImportRowDto) => r.decision === "pending";
    const here = rows.find(isPending);
    // Of a filter that has them all, the first loaded is the first there is.
    const first = here ?? (await nextUnresolved(batchId).catch(failedToRead));
    if (!first || typeof first !== "object") return;
    goTo([first.id], here || filter === "unresolved" ? filter : "all", mayMove);
  };
  const commitFocus = useRef<(() => boolean) | null>(null);
  const commit = () => {
    setRefusal(null);
    commitFocus.current = focusGuard();
    void running.commit(batch);
  };
  const prepareAgain = async (accountId: string) => {
    setDialog(null);
    if (accountId === batch.accountId) return;
    if (!(await running.setAccount(batch, accountId))) return;
    setRefusal(null);
    setSelection(picked(filter));
    void refreshReview(qc, batchId);
    if (document.activeElement === document.body || document.activeElement === change.current) focusPageTitle();
  };
  // Why one of them recorded nothing: this page may be another one than asked, if the user left and came back.
  const { refused, takeRefused } = running;
  useEffect(() => {
    if (refused?.batchId !== batchId) return;
    takeRefused();
    void refreshReview(qc, batchId); // it may have been done, and only its answer failed
    if (refused.of === "account") return setDialog({ type: "account", accountId: refused.accountId, refusal: refused.error });
    const { why } = refused;
    // Asked before the user left: only the title that took focus on coming back gives it up.
    const mayMove = commitFocus.current ?? (() => isFocusFree("[data-page-title]"));
    commitFocus.current = null;
    setRefusal(why);
    if (why.type === "needs_review" && why.rowIds.length > 0) {
      setSelection(picked(filter));
      goTo(why.rowIds, "unresolved", mayMove);
    } else if (!mayMove()) return;
    else if (isArchived) focusArchived();
    else primary.current?.focus();
  }, [refused]); // eslint-disable-line react-hooks/exhaustive-deps -- once for each refusal

  // What is on screen and couldn't be read again: it may be old by now. And the balances, which nothing else says are missing.
  const unknowns = useQuery({ ...unknownQuery(batchId), enabled: !isWorkbook }); // its page matches every name
  const tellsAmounts = batch.warnings.some((w) => w.code === "opening_balance_changes" && w.accountIds.length === 1);
  const book = useQuery({ ...workbookQuery(batchId), enabled: tellsAmounts });
  const stale = [review, query, unknowns, ...(tellsAmounts ? [book] : [])].filter((q) => q.isError && (q.data !== undefined || q === book) && !(q === query && query.isFetchNextPageError));

  const ids = { stale: `${id}-stale`, left: `${id}-left`, archived: `${id}-archived`, none: `${id}-none`, account: `${id}-account`, empty: `${id}-empty` };
  const { unresolved } = batch.counts;
  const isMissing = query.isError && query.data === undefined && isNotImplemented(query.error);
  // The last change of its page is still being saved: what is recorded is what that leaves.
  const waits = lock.locked || isBookChanging || isMissing || (!account && !isWorkbook) || review.isError; // Commit names the account it writes to
  /** No month ticked, or nothing to import in them: the workbook's page is the way out. */
  const isEmpty = isWorkbook && batch.counts.all === 0;
  const isStopped = unresolved > 0 || isArchived || isEmpty || !batch.canCommit;
  const reasons = [whileRunning["aria-describedby"], isMissing && ids.none, review.isError && ids.stale, !account && !isWorkbook && ids.account, isEmpty && ids.empty, unresolved > 0 && ids.left, ...archived.map((accountId) => archivedNotice(ids.archived, accountId))];
  const press = () => {
    if (waits) return;
    if (unresolved > 0) void goToUnresolved();
    else if (isArchived) focusArchived();
    else if (isEmpty) change.current?.focus();
    else if (batch.canCommit) {
      focusPressed(primary.current!);
      commit();
    }
  };

  const isOwn = running.batchId === batchId;
  const isHeld = running.isRunning && !isOwn;
  // Its notice takes the table's place, and the focus that was in it.
  useEffect(() => {
    if (isHeld && document.activeElement === document.body) focusPageTitle();
  }, [isHeld]);
  const body = () => {
    if (isOwn && running.shown) return <ProgressBlock progress={running.shown} fileName={batch.fileName} onCancel={running.cancel} />;
    if (isHeld) return <p className="text-muted-foreground text-sm">{t("import.review.otherRunning")}</p>;
    if (isMissing)
      return (
        <div id={ids.none}>
          <NotAvailable className="justify-center rounded-lg border p-8" />
        </div>
      );
    if (query.isError && query.data === undefined) return <LoadError error={query.error} onRetry={() => void query.refetch()} />;
    if (query.data === undefined)
      return (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      );
    if (isEmpty)
      return (
        <p id={ids.empty} className="text-muted-foreground text-sm">
          {t("import.review.emptyBook")}
        </p>
      );
    if (rows.length === 0 && missing === 0)
      return (
        <p className="text-muted-foreground flex items-center gap-2 text-sm">
          {filter === "unresolved" && <Check aria-hidden className="size-4 shrink-0" />}
          <span>{t(filter !== "unresolved" ? "import.review.emptyFilter" : isArchived ? "import.review.allResolvedBlocked" : "import.review.allResolved")}</span>
        </p>
      );
    return (
      <ReviewTable
        key={filter}
        ref={table}
        rows={rows}
        missing={missing}
        need={need}
        isBusy={query.isFetching}
        lock={lock}
        words={words}
        selection={selection}
        onSelect={(row) => {
          const next = toggle(selection, row);
          setSelection(countSelected(next, total, rows) === 0 ? picked(filter) : next);
        }}
        onSelectAll={(isAll) => setSelection(isAll ? everything(filter) : picked(filter))}
        onOpen={openRow}
        onAct={(row, action) => void act(row, action)}
      />
    );
  };

  const seeBook = () => void navigate({ to: "/import/$batchId/workbook", params: { batchId }, state: { isFromReview: true } });
  const focusBack = () => {
    if (table.current && returnTo.current) table.current.focus(returnTo.current);
    else focusPrimary();
  };
  /** To the bar's button while the bar is there, else to where the user was in the table. */
  const focusBar = (button: HTMLButtonElement | null) => {
    if (button) button.focus();
    else if (table.current) table.current.focusLast();
    else focusPrimary();
  };
  /** Focus after a dialog closes; the table takes it when its rows are there. */
  const closing = (act: () => void) => (e: Event) => {
    e.preventDefault();
    act();
  };
  return (
    <>
      {createPortal(
        <PrimaryButton
          ref={primary}
          account={isWorkbook ? undefined : (account?.name ?? "")}
          transactions={batch.transactionCount}
          unresolved={unresolved}
          isStopped={isStopped || waits}
          isBusy={(isOwn && running.isCommitting) || isBookChanging}
          aria-describedby={reasons.filter(Boolean).join(" ") || undefined}
          onClick={press}
        />,
        primarySlot,
      )}
      <SummaryLine
        batch={batch}
        account={account?.name}
        leftId={ids.left}
        lock={lock}
        change={change}
        onChange={() => (isWorkbook ? seeBook() : setDialog({ type: "account", accountId: batch.accountId ?? "" }))}
      />
      <QueryNote query={accountList} id={ids.account} primary={primary} />
      {refusal && (
        <ErrorAlert>
          <p>{commitRefusalText(t, refusal)}</p>
        </ErrorAlert>
      )}
      <StaleNote queries={stale} isBusy={tellsAmounts && book.isFetching} id={ids.stale} primary={primary} />
      <Notices
        batch={batch}
        balances={book.data?.balances}
        isReadingBalances={book.isFetching}
        names={names}
        archivedId={ids.archived}
        isBusy={isSaving}
        lock={whileRunning}
        seeArchived={seeArchived}
        onSee={(rowIds) => {
          goTo(rowIds, "all", focusGuard());
          setSelection(picked("all", rowIds));
        }}
        onSeeBook={seeBook}
      />
      {!isWorkbook && (
        <UnknownPanel
          batchId={batchId}
          profileId={batch.profileId}
          lock={lock}
          resolve={async (...name) => {
            try {
              return (await changes.resolve(...name)) !== null;
            } catch (raw) {
              failedToast(raw);
              return false;
            }
          }}
          focusFilters={focusFilters}
        />
      )}
      <div ref={filters} className="flex min-h-9 shrink-0 items-center">
        {selected === 0 ? (
          <Filters filter={filter} counts={batch.counts} lock={whileRunning} onFilter={show} />
        ) : (
          <SelectionBar
            selected={selected}
            lock={lock}
            setCategory={setCategory}
            onSetCategory={() => setDialog({ type: "category" })}
            share={shareButton}
            onShare={openShare}
            onOmit={omitSelected}
            onClear={() => {
              setSelection(picked(filter));
              setTimeout(focusFilters, 0);
            }}
          />
        )}
      </div>
      <div className="flex min-h-[296px] flex-1 flex-col gap-3">
        <RetryArea isBusy={query.isFetching} primary={primary}>
          {body()}
          {query.isFetchNextPageError && <LoadError error={query.error} onRetry={() => void query.fetchNextPage()} />}
        </RetryArea>
      </div>
      {dialog?.type === "row" && (
        <RowDialog
          row={dialog.row}
          isWorkbook={isWorkbook}
          isNext={dialog.isNext}
          asked={dialog.asked}
          hasNext={unresolved > (dialog.row.decision === "pending" ? 1 : 0)}
          lock={lock}
          onCancel={() => setDialog(null)}
          onSave={saveRow}
          onCloseAutoFocus={closing(focusBack)}
        />
      )}
      {dialog?.type === "rule" && (
        <SaveRuleDialog start={dialog.start} reviewId={batchId} onSaved={ruleSaved} onClose={() => setDialog(null)} onCloseAutoFocus={closing(focusBack)} />
      )}
      {dialog?.type === "share" && (
        <ShareDialog
          rows={dialog.rows.map((r) => loaded.get(r.id) ?? r)}
          batch={batch}
          accounts={accounts}
          lock={lock}
          onCancel={() => setDialog(null)}
          onSave={(split, isUsual) => share(dialog, split, isUsual)}
          onCloseAutoFocus={closing(() => (dialog.isFromMenu ? focusBack() : focusBar(shareButton.current)))}
        />
      )}
      {dialog?.type === "category" && (
        <CategoryDialog
          count={selected}
          lock={whileRunning}
          onCancel={() => setDialog(null)}
          onSave={categorise}
          onCloseAutoFocus={closing(() => focusBar(setCategory.current))}
        />
      )}
      {dialog?.type === "account" && (
        <AccountDialog
          current={account}
          accountId={dialog.accountId}
          refusal={dialog.refusal}
          onCancel={() => setDialog(null)}
          onChoose={(next) => void prepareAgain(next)}
          onCloseAutoFocus={closing(() => change.current?.focus())}
        />
      )}
    </>
  );
}
