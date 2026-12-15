import { useEffect, useMemo, useRef, useState } from "react";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox, Plus } from "lucide-react";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type NewTxInput,
  type TxDetailDto,
  type TxRowDto,
  type View,
} from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { NotAvailable } from "@/components/NotAvailable";
import { Button } from "@/components/ui/button";
import type { NewTx } from "@/features/cards/wire";
import { errorCopyKey, isNotImplemented } from "@/lib/api-errors";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { categoryName } from "./categoryOptions";
import { DrillDownLine } from "./DrillDownLine";
import { refreshAfterTxWrite, txListKey } from "./refresh";
import { StateBlock } from "./StateBlock";
import { TransactionsTable } from "./TransactionsTable";
import { AccountOptions, TxDialog } from "./TxDialog";
import { createTx, previewInstallments } from "./txCommands";
import { firstLoad, treeQuery, useTxDialogData } from "./useTxDialogData";

/** A report drill-down (budget.md "Drill-down"): category with descendants and a date range. */
export interface TxFilter {
  categoryId?: string;
  from?: string;
  to?: string;
}

/** The drill-down as the link gave it, for the filter line's words (at most one period). */
export interface DrillDown {
  categoryId?: string;
  day?: string;
  month?: string;
  year?: string;
}

export interface TransactionsPageProps {
  accountId?: string;
  filter?: TxFilter;
  drillDown?: DrillDown;
  onAccountIdChange: (accountId: string | undefined, options?: { replace?: boolean }) => void;
  /** Removes the drill-down from the URL, keeping the account filter (DEC-61). */
  onClearDrillDown?: () => void;
}

const NO_FILTER: TxFilter = {};

const PAGE_SIZE = 100; // design Q8
const NO_ROWS: TxRowDto[] = [];
// M1 has one member, so the combined view is everything (Q1); the lens switcher (M3) sets it.
const VIEW: View = "combined";
const UNDO_MS = 8000; // MASTER §7.2 undo toast

/** The open dialog; `key` identifies one opening so late answers can't touch a newer one. */
type OpenDialog = ({ mode: "create" } | { mode: "edit"; detail: TxDetailDto }) & { key: number };

export function TransactionsPage({
  accountId,
  filter = NO_FILTER,
  drillDown,
  onAccountIdChange,
  onClearDrillDown,
}: TransactionsPageProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const title = useRef<HTMLHeadingElement>(null);
  const queryClient = useQueryClient();
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  // Bumped by every request to open a dialog; an answer for an older request is dropped (F1).
  const lastOpen = useRef(0);
  const close = (key: number) => setDialog((d) => (d?.key === key ? null : d));
  const { accounts, accountOptions, budgetMode, categories, trees, treesSettled, support, supportFailure } = useTxDialogData();
  const list = useInfiniteQuery({
    queryKey: [...txListKey, { accountId, ...filter }],
    queryFn: ({ pageParam }) =>
      api.tx.list({ view: VIEW, accountId, ...filter, limit: PAGE_SIZE, cursor: pageParam }),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.nextCursor,
  });
  // Stable across renders that don't change the pages, so the table keeps its row model (F31).
  const rows = useMemo(() => list.data?.pages.flatMap((p) => p.items) ?? NO_ROWS, [list.data]);
  // Q12: the core answers NOT_IMPLEMENTED until the transactions slice lands.
  const notAvailable = list.isError && isNotImplemented(list.error);

  // The filter line's words (pages/transactions.md, DEC-61). The category is named from the
  // trees; an id both trees answered without "no longer exists"; while a tree can't answer
  // (failed or not available) it is "una categoría", so the filter is never silent
  // (Q-u3-filterline-1). Only a tree's first load holds the line back: a failed tree being
  // fetched again is pending once more, but the line it showed stays.
  const period = drillDown?.day
    ? names.dayInText(drillDown.day)
    : drillDown?.month
      ? names.inText(drillDown.month)
      : drillDown?.year;
  const categoryId = drillDown?.categoryId;
  const named =
    categoryId === undefined
      ? undefined
      : (categoryName(trees.expense.data ?? [], categoryId) ?? categoryName(trees.income.data ?? [], categoryId));
  const category =
    categoryId === undefined || named !== undefined
      ? named
      : trees.expense.isSuccess && trees.income.isSuccess
        ? t("tx.unknownCategory")
        : firstLoad(trees.expense) || firstLoad(trees.income)
          ? undefined
          : t("tx.someCategory");
  const lineShown = !!onClearDrillDown && (categoryId !== undefined ? category !== undefined : period !== undefined);
  const clearDrillDown = () => {
    onClearDrillDown?.();
    title.current?.focus(); // the line goes away: focus isn't lost with it
  };

  // Lists, balances and reports change with every write; one page refetched per list (F8).
  const refresh = () => refreshAfterTxWrite(queryClient);

  // An account id the household doesn't have (deleted, or a stale link) would filter the
  // list while the select shows "Todas las cuentas": drop it once the accounts are known (F33).
  const unknownAccount =
    accountId !== undefined && accounts.isSuccess && !accountOptions.some((a) => a.id === accountId);
  useEffect(() => {
    if (unknownAccount) onAccountIdChange(undefined, { replace: true });
  }, [unknownAccount, onAccountIdChange]);

  // Failures of actions outside a form (MASTER §7.2): an error toast with the code's copy.
  const toastError = (raw: unknown) => toast.error(t(errorCopyKey(ApiError.from(raw).code)));

  // Where focus goes once a save or delete shows in the list (DEC-112, transactions.md Focus):
  // the saved row, else the next row, else the previous, else "Nuevo" (R11 a, c).
  const section = useRef<HTMLElement>(null);
  const nuevo = useRef<HTMLButtonElement>(null);
  const opener = useRef<Element | null>(null);
  const rowIds = useMemo(() => rows.map((r) => r.id), [rows]);
  const focusAfter = useFocusAfterRefetch(rowIds, list.dataUpdatedAt, (id) => {
    const el = section.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`);
    el?.focus();
    return !!el;
  });
  const focusNuevo = () => (nuevo.current?.disabled ? title.current : nuevo.current)?.focus();
  const rememberOpener = () => (opener.current = document.activeElement);

  const openCreate = () => {
    rememberOpener();
    setDialog({ mode: "create", key: ++lastOpen.current });
  };

  const open = async (row: TxRowDto) => {
    rememberOpener();
    const key = ++lastOpen.current;
    try {
      const [detail] = await Promise.all([
        queryClient.fetchQuery({
          queryKey: ["tx", "detail", row.id],
          queryFn: () => api.tx.get(row.id),
        }),
        // A failed tree still lets the dialog open; the page alert says what failed.
        queryClient.ensureQueryData(treeQuery("expense")).catch(() => undefined),
        queryClient.ensureQueryData(treeQuery("income")).catch(() => undefined),
      ]);
      if (key === lastOpen.current) setDialog({ mode: "edit", detail, key });
    } catch (raw) {
      if (key === lastOpen.current) toastError(raw); // an abandoned opening stays silent (F44)
    }
  };

  // A failed next page is reported once; paging stops until the list is refetched.
  const loadMore = async () => {
    const result = await list.fetchNextPage();
    if (result.isError) toastError(result.error);
  };

  const save = async (target: OpenDialog, input: NewTx) => {
    // Only M1's types are editable (DEC-109), so an edit is always a `NewTxInput`.
    const saved =
      target.mode === "edit" ? await api.tx.update(target.detail.id, input as NewTxInput) : await createTx(input);
    focusAfter.arm(saved.id, opener.current, focusNuevo);
    close(target.key);
    void refresh();
  };

  const restore = async (id: string) => {
    try {
      await api.tx.restore(id);
    } catch (raw) {
      toastError(raw);
      return;
    }
    void refresh();
  };

  const remove = async (key: number, id: string) => {
    try {
      await api.tx.delete(id);
    } catch (raw) {
      toastError(raw); // the dialog stays open, nothing changed
      return;
    }
    focusAfter.arm(id, opener.current, focusNuevo);
    close(key);
    void refresh();
    toast(t("tx.deleted"), {
      duration: UNDO_MS,
      action: { label: t("tx.undo"), onClick: () => void restore(id) },
    });
  };

  return (
    <section ref={section} className="flex min-h-0 flex-1 flex-col gap-4">
      <header className="flex h-11 items-center gap-3">
        <h2 ref={title} tabIndex={-1} className="text-xl font-semibold focus-visible:outline-hidden">
          {t("tx.title")}
        </h2>
        <label htmlFor="tx-filter" className="sr-only">
          {t("tx.filterLabel")}
        </label>
        <select
          id="tx-filter"
          value={accountId ?? ""}
          onChange={(e) => onAccountIdChange(e.target.value || undefined)}
          className="border-input focus-visible:ring-ring/50 ml-auto h-9 rounded-md border bg-transparent px-3 text-sm outline-none focus-visible:ring-[3px]"
        >
          <option value="">{t("tx.allAccounts")}</option>
          <AccountOptions accounts={accountOptions} />
        </select>
        <Button ref={nuevo} onClick={openCreate} disabled={notAvailable || !treesSettled}>
          <Plus aria-hidden />
          {t("tx.new")}
        </Button>
      </header>
      {lineShown && <DrillDownLine category={category} period={period} onClear={clearDrillDown} />}
      {supportFailure && !notAvailable && (
        // One alert for every failed load; its retry retries them all (F43).
        <LoadError
          error={supportFailure.error}
          onRetry={() => {
            for (const q of support) if (q.isError) void q.refetch();
            if (list.isError) void list.refetch();
          }}
        />
      )}
      {notAvailable ? (
        <NotAvailable className="justify-center rounded-lg border p-8" />
      ) : list.isPending ? (
        <p aria-busy className="text-muted-foreground text-sm">
          {t("shell.loading")}
        </p>
      ) : list.isError && !list.data ? (
        supportFailure ? null : (
          <LoadError error={list.error} onRetry={() => void list.refetch()} />
        )
      ) : rows.length === 0 ? (
        <StateBlock icon={Inbox} title={t("tx.emptyTitle")} body={t("tx.emptyBody")} />
      ) : (
        <TransactionsTable
          rows={rows}
          hasMore={list.hasNextPage && !list.isFetchNextPageError}
          loadingMore={list.isFetchingNextPage}
          onLoadMore={() => void loadMore()}
          onOpen={(row) => void open(row)}
        />
      )}
      {dialog && (
        <TxDialog
          open
          key={dialog.key}
          onOpenChange={(isOpen) => !isOpen && close(dialog.key)}
          mode={dialog.mode}
          initial={dialog.mode === "edit" ? dialog.detail : undefined}
          accounts={accountOptions}
          categories={categories}
          budgetMode={budgetMode}
          previewInstallments={previewInstallments}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
          onSubmit={(input) => save(dialog, input)}
          onDelete={dialog.mode === "edit" ? () => remove(dialog.key, dialog.detail.id) : undefined}
        />
      )}
    </section>
  );
}
