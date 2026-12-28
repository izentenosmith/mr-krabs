import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import { toast } from "sonner";
import { api, ApiError, type ImportBatchDto, type ImportFilter, type ImportRowDto, type ImportRowPatch, type ImportRowsChangeDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { focusPageTitle } from "@/components/PageTitle";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { LockedButton } from "@/features/recurring/LockedButton";
import { useRuleData } from "@/features/rules/queries";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";

import { commitRefusalText, useLockedWhileRunning, useRunningImport, type CommitRefusal } from "../ImportProvider";
import { ProgressBlock } from "../ProgressBlock";
import { importQuery } from "../queries";
import { RetryArea } from "../RetryArea";
import { useCount } from "../useCount";
import { AccountDialog } from "./AccountDialog";
import { CategoryDialog } from "./CategoryDialog";
import { Notices } from "./Notices";
import { PrimaryButton } from "./PrimaryButton";
import { FILTERS, nextUnresolved, refreshReview } from "./queries";
import { ReviewTable, type ReviewTableHandle, type Target } from "./ReviewTable";
import { RowDialog } from "./RowDialog";
import { countSelected, EVERYTHING, NOTHING, sent, toggle, without, type Selection } from "./selection";
import { SummaryLine } from "./SummaryLine";
import { UnknownPanel } from "./UnknownPanel";
import { useReviewRows } from "./useReviewRows";
import { useRowWords } from "./words";

type OpenDialog = { type: "row"; row: ImportRowDto; isNext: boolean } | { type: "category" } | { type: "account"; accountId: string; refusal?: ApiError };

/**
 * One statement's review, loaded and still open: everything under its title (pages/importar.md). Its
 * primary goes in the page's header, which is there before the review is: `primarySlot`.
 */
export function Review({ batch, filter: asked, primarySlot }: { batch: ImportBatchDto; filter?: ImportFilter; primarySlot: HTMLElement }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const count = useCount();
  const id = useId();
  const batchId = batch.id;
  const running = useRunningImport();
  const { accounts, names } = useRuleData();
  const words = useRowWords(names);
  const account = accounts.find((a) => a.id === batch.accountId);

  // It opens on what is left to do, and stays there until the user chooses another.
  const [opensOn] = useState<ImportFilter>(() => (batch.counts.unresolved > 0 ? "unresolved" : "all"));
  const filter = asked ?? opensOn;
  const total = batch.counts[filter];
  const { query, rows, missing, need } = useReviewRows(batchId, filter, total);

  const [selection, setSelection] = useState<Selection>(NOTHING);
  const selected = countSelected(selection, total);
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const [refusal, setRefusal] = useState<CommitRefusal | null>(null);
  const [isSaving, setSaving] = useState(false);
  const [isCommitting, setCommitting] = useState(false);

  const table = useRef<ReviewTableHandle>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const change = useRef<HTMLButtonElement>(null);
  const setCategory = useRef<HTMLButtonElement>(null);
  const filters = useRef<HTMLDivElement>(null);
  const focusFilters = () => filters.current?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"], [data-clear]')?.focus();
  const focusPrimary = () => {
    if (primary.current?.getAttribute("aria-disabled") === "true") focusFilters();
    else primary.current?.focus();
  };

  // One change of rows at a time (R5), and none while an import runs.
  const whileRunning = useLockedWhileRunning();
  const lock = whileRunning.locked ? whileRunning : { locked: isSaving };

  const show = (next: ImportFilter) => {
    if (next !== filter) void navigate({ to: "/import/$batchId", params: { batchId }, search: { filter: next }, replace: true });
  };
  /** A row to focus once the table that shows it is there. */
  const [awaited, setAwaited] = useState<{ target: Target; filter: ImportFilter } | null>(null);
  // The table comes with its rows, on a render of its own.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!awaited || awaited.filter !== filter || !table.current) return;
    setAwaited(null);
    table.current.focus(awaited.target);
  });

  // Rows that left the filter are no longer picked: nothing acts on what isn't there.
  const seen = useRef({ filter, ids: [] as string[] });
  useEffect(() => {
    const before = seen.current;
    const ids = rows.map((r) => r.id);
    seen.current = { filter, ids };
    if (before.filter !== filter) return;
    const now = new Set(ids);
    setSelection((s) => without(s, before.ids.filter((row) => !now.has(row))));
  }, [rows, filter]);

  // A change that leaves the filter empty takes the row, and the table, that had focus.
  const hasChanged = useRef(false);
  useEffect(() => {
    if (!hasChanged.current || query.isFetching) return;
    hasChanged.current = false;
    if (rows.length === 0 && document.activeElement === document.body && !dialog) focusPrimary();
  });

  /** Sends one change; `null` when it can't start, or the review is gone and the page says so. */
  const write = async (call: () => Promise<ImportRowsChangeDto>) => {
    if (lock.locked) return null;
    setSaving(true);
    try {
      const answer = await call();
      setRefusal(null);
      if (answer.batch) qc.setQueryData(importQuery(batchId).queryKey, answer.batch);
      else void qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey });
      hasChanged.current = true;
      void refreshReview(qc, batchId);
      return answer;
    } catch (raw) {
      if (ApiError.from(raw).code === "NOT_FOUND") {
        const isOpen = await qc.fetchQuery({ ...importQuery(batchId), staleTime: 0, retry: false }).then(
          (now) => now.status === "staged",
          (again: unknown) => ApiError.from(again).code !== "NOT_FOUND",
        );
        if (!isOpen) return null;
      }
      throw raw;
    } finally {
      setSaving(false);
    }
  };
  const failedToast = (raw: unknown) => (isNotImplemented(raw) ? notAvailableToast(t) : toast.error(t(answerCopyKey(raw))));
  const update = (rowsSent: Parameters<typeof api.import.updateRows>[0]["rows"], patch: ImportRowPatch) =>
    write(() => api.import.updateRows({ batchId, rows: rowsSent, patch }));

  /** The row, else the one that takes its place when the filter lets it go. */
  const near = (row: string): Target => {
    const order = seen.current.ids;
    const at = order.indexOf(row);
    return { ids: at < 0 ? [row] : [...order.slice(at), ...order.slice(0, at).reverse()] };
  };
  const returnTo = useRef<Target | null>(null);
  const openRow = (row: ImportRowDto) => {
    returnTo.current = near(row.id);
    setDialog({ type: "row", row, isNext: false });
  };
  const saveRow = async (row: ImportRowDto, patch: ImportRowPatch, goesOn: boolean) => {
    const back = near(row.id);
    if (Object.keys(patch).length > 0 && !(await update({ type: "ids", ids: [row.id] }, patch))) return;
    returnTo.current = back;
    const next = goesOn ? await nextUnresolved(batchId, row.line).catch(failedToast) : undefined;
    if (next && typeof next === "object" && next.id !== row.id) {
      returnTo.current = near(next.id);
      setDialog({ type: "row", row: next, isNext: true });
    } else setDialog(null);
  };
  const omit = async (row: ImportRowDto, isOmitted: boolean) => {
    const back = near(row.id);
    try {
      if (await update({ type: "ids", ids: [row.id] }, { choice: { type: isOmitted ? "skip" : "restore" } })) setAwaited({ target: back, filter });
    } catch (raw) {
      failedToast(raw);
    }
  };

  const endSelection = () => {
    setSelection(NOTHING);
    if (table.current) table.current.focusLast();
    else focusPrimary();
  };
  const omitSelected = async () => {
    try {
      if (await update(sent(selection, filter), { choice: { type: "skip" } })) endSelection();
    } catch (raw) {
      failedToast(raw);
    }
  };
  const categorise = async (categoryId: string) => {
    const answer = await update(sent(selection, filter), { categoryId });
    if (!answer) return;
    const { changed, skipped } = answer;
    const stayed = skipped > 0 && ` ${t("import.review.stayed", { count: skipped, n: count(skipped) })}`;
    toast(changed === 0 ? t("import.review.categorySetNone") : `${t("import.review.categorySet", { count: changed, n: count(changed) })}${stayed || ""}`);
    setSelection(NOTHING);
    setDialog(null);
  };

  const isArchived = batch.warnings.some((w) => w.code === "account_archived");
  const goToUnresolved = async () => {
    const isPending = (r: ImportRowDto) => r.decision === "pending";
    const here = rows.find(isPending);
    // Of a filter that has them all, the first loaded is the first there is.
    const first = here ?? (await nextUnresolved(batchId).catch(failedToast));
    if (!first || typeof first !== "object") return;
    const shows = here || filter === "unresolved" ? filter : "all";
    show(shows);
    setAwaited({ target: { ids: [first.id], isAwaited: true }, filter: shows });
  };
  const commit = async () => {
    setRefusal(null);
    setCommitting(true);
    const answer = await running.commit(batch);
    setCommitting(false);
    if (!answer) return;
    setRefusal(answer);
    void refreshReview(qc, batchId);
    const now = qc.getQueryData<ImportBatchDto>(importQuery(batchId).queryKey);
    if (answer.type === "needs_review" && answer.rowIds.length > 0) {
      setSelection(NOTHING);
      show("unresolved");
      setAwaited({ target: { ids: answer.rowIds, isAwaited: true }, filter: "unresolved" });
    } else if (now?.warnings.some((w) => w.code === "account_archived")) change.current?.focus();
    else primary.current?.focus();
  };
  const prepareAgain = async (accountId: string) => {
    setDialog(null);
    if (accountId === batch.accountId) return;
    try {
      await running.setAccount(batch, accountId);
      setRefusal(null);
      setSelection(NOTHING);
      void refreshReview(qc, batchId);
      if (document.activeElement === document.body || document.activeElement === change.current) focusPageTitle();
    } catch (raw) {
      setDialog({ type: "account", accountId, refusal: ApiError.from(raw) });
    }
  };

  const ids = { left: `${id}-left`, archived: `${id}-archived`, none: `${id}-none` };
  const { unresolved } = batch.counts;
  const isMissing = query.isError && query.data === undefined && isNotImplemented(query.error);
  const waits = lock.locked || isMissing;
  const isStopped = unresolved > 0 || isArchived || !batch.canCommit;
  const reasons = [whileRunning["aria-describedby"], isMissing && ids.none, unresolved > 0 && ids.left, isArchived && ids.archived];
  const press = () => {
    if (waits) return;
    if (unresolved > 0) void goToUnresolved();
    else if (isArchived) change.current?.focus();
    else if (batch.canCommit) void commit();
  };

  const isOwn = running.batchId === batchId;
  const body = () => {
    if (isOwn && running.shown) return <ProgressBlock progress={running.shown} fileName={batch.fileName} onCancel={running.cancel} />;
    if (running.isRunning && !isOwn) return <p className="text-muted-foreground text-sm">{t("import.review.otherRunning")}</p>;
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
        onSelect={(row) => setSelection((s) => toggle(s, row))}
        onSelectAll={() => setSelection(selected === total ? NOTHING : EVERYTHING)}
        onOpen={openRow}
        onOmit={(row, isOmitted) => void omit(row, isOmitted)}
      />
    );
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
          account={account?.name ?? ""}
          transactions={batch.transactionCount}
          unresolved={unresolved}
          isStopped={isStopped || waits}
          isBusy={isCommitting}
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
        onChange={() => setDialog({ type: "account", accountId: batch.accountId ?? "" })}
      />
      {refusal && (
        <ErrorAlert>
          <p>{commitRefusalText(t, count, refusal)}</p>
        </ErrorAlert>
      )}
      <Notices
        batch={batch}
        names={names}
        archivedId={ids.archived}
        isBusy={isSaving}
        onSee={(rowIds) => {
          show("all");
          setSelection({ type: "ids", ids: new Set(rowIds) });
          setAwaited({ target: { ids: rowIds, isAwaited: true }, filter: "all" });
        }}
      />
      <UnknownPanel
        batchId={batchId}
        lock={lock}
        resolve={async (name, appliesTo, categoryId) => {
          try {
            return (await write(() => api.import.resolveCategory({ batchId, name, appliesTo, target: { type: "category", categoryId } }))) !== null;
          } catch (raw) {
            failedToast(raw);
            return false;
          }
        }}
        focusFilters={focusFilters}
      />
      <div ref={filters} className="flex min-h-9 shrink-0 items-center">
        {selected === 0 ? (
          <Filters filter={filter} counts={batch.counts} lock={whileRunning} onFilter={show} />
        ) : (
          <div role="group" aria-label={t("import.review.selected", { count: selected, n: count(selected) })} className="flex items-center gap-2 text-sm">
            <span role="status" className="tabular-nums">
              {t("import.review.selected", { count: selected, n: count(selected) })}
            </span>
            <LockedButton {...lock} ref={setCategory} variant="outline" size="sm" onClick={() => setDialog({ type: "category" })}>
              {t("import.review.setCategory")}
            </LockedButton>
            <LockedButton {...lock} variant="outline" size="sm" onClick={() => void omitSelected()}>
              {t("import.review.skip")}
            </LockedButton>
            <LockedButton
              locked={false}
              variant="ghost"
              size="sm"
              data-clear=""
              onClick={() => {
                setSelection(NOTHING);
                setTimeout(focusFilters, 0);
              }}
            >
              {t("import.review.clearSelection")}
            </LockedButton>
          </div>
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
          isNext={dialog.isNext}
          hasNext={unresolved > (dialog.row.decision === "pending" ? 1 : 0)}
          lock={lock}
          onCancel={() => setDialog(null)}
          onSave={saveRow}
          onCloseAutoFocus={closing(() => {
            if (table.current && returnTo.current) table.current.focus(returnTo.current);
            else focusPrimary();
          })}
        />
      )}
      {dialog?.type === "category" && (
        <CategoryDialog
          count={selected}
          lock={whileRunning}
          onCancel={() => setDialog(null)}
          onSave={categorise}
          onCloseAutoFocus={closing(() => {
            if (setCategory.current) setCategory.current.focus();
            else if (table.current) table.current.focusLast();
            else focusPrimary();
          })}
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

function Filters({
  filter,
  counts,
  lock,
  onFilter,
}: {
  filter: ImportFilter;
  counts: ImportBatchDto["counts"];
  lock: { locked: boolean; "aria-describedby"?: string };
  onFilter: (filter: ImportFilter) => void;
}) {
  const { t } = useTranslation();
  const count = useCount();
  return (
    <ToggleGroup
      type="single"
      variant="outline"
      size="sm"
      value={filter}
      onValueChange={(v) => v && !lock.locked && onFilter(v as ImportFilter)}
      aria-label={t("import.review.filterLabel")}
    >
      {FILTERS.map((f) => (
        <ToggleGroupItem
          key={f}
          value={f}
          aria-disabled={lock.locked || undefined}
          aria-describedby={lock["aria-describedby"]}
          className="flex-none px-3 aria-disabled:opacity-50"
        >
          {t(`import.review.filter.${f}`)} <span className="text-muted-foreground tabular-nums">{count(counts[f])}</span>
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}

