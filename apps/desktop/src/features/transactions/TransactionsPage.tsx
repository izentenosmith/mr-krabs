import { useEffect, useMemo, useRef, useState } from "react";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Inbox, Plus } from "lucide-react";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type NewTxInput,
  type TxDetailDto,
  type TxEditDetailsInput,
  type TxRowDto,
} from "@mr-krabs/api-client";

import { MemberOptions } from "@/components/form/MemberOptions";
import { LoadError } from "@/components/LoadError";
import { accountsListQuery } from "@/features/accounts/queries";
import { useLens } from "@/features/lens/lens";
import { rulesQuery } from "@/features/recurring/queries";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { takeNewTx, useNewTxAsked } from "@/features/shell/newTx";
import { SaveRuleDialog } from "@/features/rules/SaveRuleDialog";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { isNotImplemented } from "@/lib/api-errors";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { categoryName } from "./categoryOptions";
import { DrillDownLine } from "./DrillDownLine";
import { ExportCsvButton } from "./ExportCsvButton";
import { refreshAfterTxWrite, rereadTx, txListKey } from "./refresh";
import { useParticipantNames } from "./settlement";
import { StateBlock } from "./StateBlock";
import { TransactionsTable } from "./TransactionsTable";
import { AccountOptions, TxDialog } from "./TxDialog";
import { firstLoad, treeQuery, useTxDialogData } from "./useTxDialogData";
import { useRuleOffer } from "./useRuleOffer";
import { useTxDelete } from "./useTxDelete";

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
  /** The member filter (`?memberId=`, DEC-201 Q6): entries attributed to that member. */
  memberId?: string;
  filter?: TxFilter;
  drillDown?: DrillDown;
  onAccountIdChange: (accountId: string | undefined, options?: { replace?: boolean }) => void;
  onMemberIdChange?: (memberId: string | undefined, options?: { replace?: boolean }) => void;
  /** Removes the drill-down from the URL, keeping the account filter (DEC-61). */
  onClearDrillDown?: () => void;
  /** `?entryId=`: open that entry's dialog over the list (the link from Liquidar cuentas, M3 U3). */
  entryId?: string;
  /** Removes `entryId` from the URL, replacing history (R12). */
  onEntryDone?: () => void;
}

const NO_FILTER: TxFilter = {};

const PAGE_SIZE = 100; // design Q8
const NO_ROWS: TxRowDto[] = [];

/**
 * The open dialog; `key` identifies one opening so late answers can't touch a newer one. `byId`:
 * opened from `?entryId=`, its detail still loading while `detail` is undefined.
 */
type OpenDialog = ({ mode: "create" } | { mode: "edit"; detail: TxDetailDto; byId?: false } | { mode: "edit"; detail?: TxDetailDto; byId: true }) & {
  key: number;
};

export function TransactionsPage({
  accountId,
  memberId,
  filter = NO_FILTER,
  drillDown,
  onAccountIdChange,
  onMemberIdChange,
  onClearDrillDown,
  entryId,
  onEntryDone,
}: TransactionsPageProps) {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const title = useRef<HTMLHeadingElement>(null);
  const queryClient = useQueryClient();
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  // Bumped by every request to open a dialog; an answer for an older request is dropped (F1).
  const lastOpen = useRef(0);
  const ruleOffer = useRuleOffer();
  // The lens is part of the key: an answer for a previous lens lands in its own entry and is
  // never rendered here (MASTER §5.1 Late results).
  const view = useLens();
  // A lens switch abandons an opening still waiting for tx_get: its row may not be listed in
  // the new lens (ledger F4). An open dialog holds the lens keys, so none is open here.
  useEffect(() => {
    lastOpen.current += 1;
  }, [view]);
  const { accountOptions, budgetMode, categories, household, trees, treesSettled, support, supportFailure } =
    useTxDialogData(view);
  const members = household.status === "ready" ? household.members : undefined;
  // With one member there is no member filter (DEC-201 Q6): their id is dropped like an unknown one.
  const member =
    memberId === undefined || (members?.length ?? 0) < 2
      ? undefined
      : members?.find((m) => m.id === memberId)?.displayName;
  const unknownMember = memberId !== undefined && members !== undefined && member === undefined;
  // An unknown member id is never sent: the list asks for everyone while the URL drops it (below).
  const listMemberId = unknownMember ? undefined : memberId;
  const filterAccounts = useQuery(accountsListQuery("combined"));
  const filterOptions = useMemo(() => filterAccounts.data?.map((a) => a.account) ?? [], [filterAccounts.data]);
  // A row the lens lists may sit partly on an account outside it (a transfer between my
  // personal account and a household one): its edit also offers the row's own accounts, so
  // they show and go back unchanged (F13). New entries keep the lens's accounts.
  const edited = dialog?.mode === "edit" ? (dialog.detail ?? null) : null;
  // Named in the dialog when this expense becomes a refund; a failure leaves it unnamed (DEC-523).
  const paidRuleId = edited?.recurringRuleId;
  const rules = useQuery({ ...rulesQuery, enabled: !!paidRuleId });
  const dialogAccounts = useMemo(() => {
    if (!edited) return accountOptions;
    const own = [edited.accountId, edited.toAccountId];
    const missing = filterOptions.filter((a) => own.includes(a.id) && !accountOptions.some((o) => o.id === a.id));
    return missing.length ? [...accountOptions, ...missing] : accountOptions;
  }, [edited, accountOptions, filterOptions]);
  const list = useInfiniteQuery({
    queryKey: [...txListKey, { view, accountId, memberId: listMemberId, ...filter }],
    queryFn: ({ pageParam }) =>
      api.tx.list({ view, accountId, memberId: listMemberId, ...filter, limit: PAGE_SIZE, cursor: pageParam }),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.nextCursor,
  });
  // Stable across renders that don't change the pages, so the table keeps its row model (F31).
  const rows = useMemo(() => list.data?.pages.flatMap((p) => p.items) ?? NO_ROWS, [list.data]);
  const participantName = useParticipantNames(rows);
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
  const drillShown = categoryId !== undefined ? category !== undefined : period !== undefined;
  // A category still being named hides the whole line, so the member alone never understates it.
  const drillWaiting = categoryId !== undefined && category === undefined;
  const lineShown = !!onClearDrillDown && !drillWaiting && (drillShown || member !== undefined);
  // What "Quitar filtro" clears: the account select keeps its choice (DEC-61).
  const isFiltered = listMemberId !== undefined || Object.values(filter).some((v) => v !== undefined);
  const clearDrillDown = () => {
    onClearDrillDown?.();
    title.current?.focus(); // the line goes away: focus isn't lost with it
  };

  // Lists, balances and reports change with every write; one page refetched per list (F8).
  const refresh = () => refreshAfterTxWrite(queryClient);

  // An account id the household doesn't have (deleted, or a stale link) would filter the
  // list while the select shows "Todas las cuentas": drop it once the accounts are known (F33).
  // The filter is not the lens (MASTER §5.1): it lists and checks the household's accounts in
  // every lens, so a switch never drops it (ledger F3).
  const unknownAccount =
    accountId !== undefined && filterAccounts.isSuccess && !filterOptions.some((a) => a.id === accountId);
  useEffect(() => {
    if (unknownAccount) onAccountIdChange(undefined, { replace: true });
  }, [unknownAccount, onAccountIdChange]);
  // The same for a member id the household doesn't have.
  useEffect(() => {
    if (unknownMember) onMemberIdChange?.(undefined, { replace: true });
  }, [unknownMember, onMemberIdChange]);

  // Failures of actions outside a form (MASTER §7.2): an error toast with the code's copy.
  const txDelete = useTxDelete();
  const toastError = txDelete.toastError;

  // Where focus goes once a save or delete shows in the list (DEC-112, transactions.md Focus):
  // the saved row, else the next row, else the previous, else "Nuevo" (R11 a, c).
  const section = useRef<HTMLElement>(null);
  const nuevo = useRef<HTMLButtonElement>(null);
  const rowIds = useMemo(() => rows.map((r) => r.id), [rows]);
  const focusAfter = useFocusAfterRefetch(rowIds, list.dataUpdatedAt, (id) => {
    const el = section.current?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(id)}"]`);
    el?.focus();
    return !!el;
  });
  const nuevoOrTitle = () => (nuevo.current?.disabled ? title.current : nuevo.current);
  const focusNuevo = () => nuevoOrTitle()?.focus();
  // The control the open dialog came from; none when a link on another page opened it.
  const opener = useRef<HTMLElement | null>(null);
  const active = () => (document.activeElement instanceof HTMLElement ? document.activeElement : null);
  // Where focus goes once no dialog is left. Given while one is still on screen, its focus trap
  // takes it back and it is lost to the page's body with the dialog (X-1018).
  const focusOnceClosed = useRef<(() => HTMLElement | null) | null>(null);
  const isDialogOpen = dialog !== null || ruleOffer.start !== null;
  useEffect(() => {
    const target = focusOnceClosed.current;
    if (isDialogOpen || !target) return;
    focusOnceClosed.current = null;
    // After the press that closed it, and only if nothing took focus meanwhile (R10): a toast doesn't
    // count, the one whose action opened the dialog is leaving. The list may be scrolled: it keeps
    // its place.
    setTimeout(() => {
      const held = document.activeElement;
      if (held !== document.body && !held?.closest("[data-sonner-toast]")) return;
      const to = target();
      (to?.isConnected ? to : nuevoOrTitle())?.focus({ preventScroll: true });
    }, 0);
  });
  /** `wrote`: a save or delete, which then arms `focusAfter` to move focus once the list refetches (R6). */
  const close = (key: number, wrote = false) => {
    if (dialog?.key === key) {
      if (dialog.mode === "edit" && dialog.byId) onEntryDone?.(); // the param goes, replacing history (R12)
      // Back to the opener (R11 b). When it is gone, or never had focus: the title while a write's
      // refetch runs (R6), else Nuevo (R11 c).
      const from = opener.current;
      const to = from?.isConnected && from !== document.body ? from : wrote ? title.current : nuevoOrTitle();
      focusAfter.opened(to); // `arm` moves focus on only from here
      focusOnceClosed.current = () => to;
    }
    setDialog((d) => (d?.key === key ? null : d));
  };

  // `?entryId=`: the dialog opens at once and its detail fills it (transactions.md "Opening one
  // entry by id"). An answer is dropped (R9) once this link is over: the dialog closed (which
  // removes the param), another dialog opened, or the page left.
  useEffect(() => {
    if (!entryId) return;
    let live = true;
    opener.current = null;
    const key = ++lastOpen.current;
    setDialog({ mode: "edit", byId: true, key });
    void (async () => {
      try {
        const [detail] = await Promise.all([
          queryClient.fetchQuery({ queryKey: ["tx", "detail", entryId], queryFn: () => api.tx.get(entryId) }),
          queryClient.ensureQueryData(treeQuery("expense")).catch(() => undefined),
          queryClient.ensureQueryData(treeQuery("income")).catch(() => undefined),
        ]);
        if (live && key === lastOpen.current) setDialog({ mode: "edit", byId: true, detail, key });
      } catch (raw) {
        if (!live || key !== lastOpen.current) return;
        focusOnceClosed.current = nuevoOrTitle;
        setDialog((d) => (d?.key === key ? null : d));
        onEntryDone?.();
        if (ApiError.from(raw).code === "NOT_FOUND") toast.error(t("settleUp.entryNotFound"));
        else toastError(raw);
      }
    })();
    return () => void (live = false);
    // Once per link: the param is removed when this dialog closes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entryId]);

  /** `from` is named, not read from the page: a press gives a button no focus in the Mac app's engine. */
  const openCreate = (from: HTMLElement | null) => {
    ruleOffer.close();
    opener.current = from;
    setDialog({ mode: "create", key: ++lastOpen.current });
  };

  // ⌘N does what Nuevo does, once Nuevo can be pressed. A cancel gives focus back to the page's
  // control that had it, else to Nuevo (§7.3 R11 b, c).
  const newTxAsked = useNewTxAsked();
  useEffect(() => {
    if (!newTxAsked || !treesSettled || !takeNewTx() || notAvailable) return;
    const from = active();
    const isControl = from && from !== title.current && section.current?.contains(from);
    openCreate(isControl ? from : nuevo.current);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per ⌘N
  }, [newTxAsked, treesSettled]);

  const open = async (row: TxRowDto) => {
    takeNewTx(); // the row is the later request: a ⌘N still waiting is dropped
    ruleOffer.close();
    opener.current = active();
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

  // Only M1's types are editable (DEC-109), so an edit is always a `NewTxInput`.
  const save = async (target: OpenDialog, input: NewTxInput, opened?: NewTxInput) =>
    afterSave(target, input, target.mode === "edit" && target.detail ? await api.tx.update(target.detail.id, input, opened) : await api.tx.create(input));
  const saveDetails = async (target: OpenDialog, input: TxEditDetailsInput, opened: TxEditDetailsInput) =>
    afterSave(target, input, await api.tx.editDetails(input, opened));

  const afterSave = (target: OpenDialog, sent: NewTxInput | TxEditDetailsInput, saved: TxDetailDto) => {
    close(target.key, true);
    focusAfter.arm(saved.id, focusNuevo);
    void refresh();
    ruleOffer.withdraw();
    const before = target.mode === "edit" ? target.detail?.categoryId : undefined;
    // Not one that changed meanwhile and the person left alone.
    const isChosen = "categoryId" in sent && sent.categoryId === saved.categoryId;
    if (before && saved.categoryId && saved.categoryId !== before && isChosen) {
      const name =
        categoryName(trees.expense.data ?? [], saved.categoryId) ?? categoryName(trees.income.data ?? [], saved.categoryId);
      void ruleOffer.offer(saved.id, name ?? t("tx.unknownCategory"));
    }
  };

  // "Crear regla" (pages/reglas.md): its toast takes focus when pressed, so the dialog gives it back
  // to the page control that had it, else to Nuevo.
  const lastFocus = useRef<HTMLElement | null>(null);
  const closeRule = () => {
    focusOnceClosed.current = () => lastFocus.current;
    ruleOffer.close();
  };

  const remove = (key: number, detail: TxDetailDto) =>
    txDelete.remove(detail, () => {
      ruleOffer.withdraw();
      close(key, true);
      focusAfter.arm(detail.id, focusNuevo);
    });

  return (
    <section
      ref={section}
      data-lens-region
      className="flex min-h-0 flex-1 flex-col gap-4"
      onFocus={(e) => {
        if (e.currentTarget.contains(e.target)) lastFocus.current = e.target;
      }}
    >
      {/* One row inside the window: the account select gives way first, and cuts its text (SB-1). */}
      <header className="flex h-11 items-center gap-3">
        <PageTitle ref={title} className="shrink-0">
          {t("tx.title")}
        </PageTitle>
        <label htmlFor="tx-filter" className="sr-only">
          {t("tx.filterLabel")}
        </label>
        <select
          id="tx-filter"
          value={accountId ?? ""}
          onChange={(e) => onAccountIdChange(e.target.value || undefined)}
          className="border-input focus-visible:ring-focus-ring ml-auto h-9 min-w-0 truncate rounded-md border bg-transparent px-3 text-sm outline-none focus-visible:ring-[3px]"
        >
          <option value="">{t("tx.allAccounts")}</option>
          <AccountOptions accounts={filterOptions} />
        </select>
        {members && members.length > 1 && onMemberIdChange && (
          <>
            <label htmlFor="tx-member" className="sr-only">
              {t("tx.member.filter")}
            </label>
            <select
              id="tx-member"
              value={memberId ?? ""}
              onChange={(e) => onMemberIdChange(e.target.value || undefined)}
              className="border-input focus-visible:ring-focus-ring h-9 max-w-40 shrink-0 truncate rounded-md border bg-transparent px-3 text-sm outline-none focus-visible:ring-[3px]"
            >
              <option value="">{t("tx.member.all")}</option>
              <MemberOptions members={members} />
            </select>
          </>
        )}
        <ExportCsvButton
          query={{ view, accountId, memberId: listMemberId, ...filter }}
          locked={notAvailable || list.isPending || rows.length === 0}
        />
        <Button ref={nuevo} onClick={() => openCreate(nuevo.current)} disabled={notAvailable || !treesSettled}>
          <Plus aria-hidden />
          {t("tx.new")}
        </Button>
      </header>
      {lineShown && (
        <DrillDownLine
          category={drillShown ? category : undefined}
          period={drillShown ? period : undefined}
          member={member}
          onClear={clearDrillDown}
        />
      )}
      {supportFailure && !notAvailable && (
        // One alert for every failed load; its retry retries them all (F43).
        <LoadError focusTitle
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
          <LoadError focusTitle error={list.error} onRetry={() => void list.refetch()} />
        )
      ) : rows.length === 0 && isFiltered ? (
        <StateBlock icon={Inbox} title={t("tx.member.noRows")}>
          <Button variant="ghost" size="sm" onClick={clearDrillDown}>
            {t("tx.clearFilter")}
          </Button>
        </StateBlock>
      ) : rows.length === 0 ? (
        <StateBlock icon={Inbox} title={t("tx.emptyTitle")} body={t("tx.emptyBody")} />
      ) : (
        <TransactionsTable
          rows={rows}
          hasMore={list.hasNextPage && !list.isFetchNextPageError}
          loadingMore={list.isFetchingNextPage}
          onLoadMore={() => void loadMore()}
          onOpen={(row) => void open(row)}
          members={members}
          showMyShare={view === "personal"}
          participantName={participantName}
        />
      )}
      {dialog && (
        <TxDialog
          open
          key={dialog.key}
          onOpenChange={(isOpen) => !isOpen && close(dialog.key)}
          mode={dialog.mode}
          initial={dialog.mode === "edit" ? dialog.detail : undefined}
          focusTitle={dialog.mode === "edit" && dialog.byId}
          accounts={dialogAccounts}
          categories={categories}
          budgetMode={budgetMode}
          household={household}
          recurringName={rules.data?.find((r) => r.id === paidRuleId)?.name}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
          categoryName={(id) => categoryName(trees.expense.data ?? [], id) ?? categoryName(trees.income.data ?? [], id)}
          onSubmit={(input, opened) => save(dialog, input, opened)}
          onEditDetails={(input, opened) => saveDetails(dialog, input, opened)}
          reread={dialog.mode === "edit" && dialog.detail ? () => rereadTx(queryClient, dialog.detail!.id) : undefined}
          onDelete={dialog.mode === "edit" && dialog.detail ? () => remove(dialog.key, dialog.detail!) : undefined}
        />
      )}
      {ruleOffer.start && (
        <SaveRuleDialog
          start={ruleOffer.start}
          onSaved={() => {
            toast(t("rules.created"));
            void queryClient.invalidateQueries({ queryKey: ["rule"] });
            closeRule();
          }}
          onClose={closeRule}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
    </section>
  );
}
