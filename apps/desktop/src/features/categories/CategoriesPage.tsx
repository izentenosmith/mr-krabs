import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Inbox, Plus } from "lucide-react";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type CategoryInput,
  type CategoryKind,
  type CategoryMoveInput,
  type CategoryNodeDto,
} from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { PageTitle } from "@/components/PageTitle";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { Button } from "@/components/ui/button";
import { GridPage } from "@/components/treegrid/GridRegion";
import { Card } from "@/components/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";
import { bootstrapKey } from "@/features/shell/bootstrap";
import { StateBlock } from "@/features/transactions/StateBlock";
import { errorCopyKey, fieldMessage, isNotImplemented } from "@/lib/api-errors";
import { undoToast } from "@/lib/undoToast";

import { CategoryTree, type Renaming } from "./CategoryTree";
import { CreateCategoryDialog } from "./CreateCategoryDialog";
import { DeleteCategoryDialog } from "./DeleteCategoryDialog";
import { MoveCategoryDialog } from "./MoveCategoryDialog";
import { categoryTreeKey, categoryTreeQuery } from "./queries";
import { ancestorsOf, moveTarget, parentOptions, visibleRows, type TreeRow } from "./tree";
import type { TreegridFocus } from "@/components/treegrid/useTreegridKeyboard";

const NO_NODES: CategoryNodeDto[] = [];

type OpenDialog =
  | { type: "create"; parentId: string | null }
  | { type: "move"; node: CategoryNodeDto; parentId: string | null }
  | { type: "delete"; node: CategoryNodeDto };

/** The row after `row`'s subtree, else the one before it (pages/categories.md, Archive / Delete). */
function neighbour(rows: TreeRow[], id: string, prefer: "next" | "previous"): string | undefined {
  const i = rows.findIndex((r) => r.node.id === id);
  if (i < 0) return undefined;
  let end = i + 1;
  while (end < rows.length && rows[end]!.level > rows[i]!.level) end++;
  const next = rows[end]?.node.id;
  const previous = rows[i - 1]?.node.id;
  return prefer === "next" ? (next ?? previous) : (previous ?? next);
}

export function CategoriesPage() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  // Both kinds: the page filters for display only, so it sees every sibling Rust orders.
  const tree = useQuery(categoryTreeQuery);
  const nodes = tree.data ?? NO_NODES;
  const [kind, setKind] = useState<CategoryKind>("expense");
  const [showArchived, setShowArchived] = useState(false);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const [renaming, setRenaming] = useState<Renaming | null>(null);
  const [focusRequest, setFocusRequest] = useState<TreegridFocus | null>(null);
  /** The last reorder, read out in the language shown. */
  const [moved, setMoved] = useState<{ name: string; n: number; m: number } | null>(null);
  // "Nueva categoría" takes focus once the tree has re-rendered without the removed rows, so
  // nothing unmounting with them (a row's menu restoring focus to its trigger) takes it back.
  const [focusNew, setFocusNew] = useState(false);
  const newButton = useRef<HTMLButtonElement>(null);
  // The row whose rename Rust is saving: until it answers no rename starts, so a result only
  // ever meets the rename that sent it (DEC-57).
  const renameSaving = useRef<string | null>(null);
  // One keyboard move at a time: the next one is computed from the refetched tree (ledger F4),
  // so after a move none is sent until the tree has new data (a failed refetch: ledger F44).
  const movePending = useRef(false);
  const movedAt = useRef<number | null>(null);
  // What is open now, read when an await resolves: a late result acts only on its own rename
  // (ledger F35) and focuses only on the kind it was made for (ledger F41).
  const renamingNow = useRef(renaming);
  const kindNow = useRef(kind);
  kindNow.current = kind;
  const dialogNow = useRef(dialog);
  dialogNow.current = dialog;
  const renameAttempt = useRef(0);
  const rows = useMemo(() => visibleRows(nodes, kind, { showArchived, collapsed }), [nodes, kind, showArchived, collapsed]);
  // A rename whose row is not shown is no longer open, already in the render that hides the row:
  // a result landing before the effect below ends it must not ask for focus (X-114).
  renamingNow.current = renaming && rows.some((r) => r.node.id === renaming.id) ? renaming : null;
  // A refetch failing keeps the cached tree (ledger F14, F43).
  const notAvailable = tree.isError && !tree.data && isNotImplemented(tree.error);
  const onFocused = useCallback(() => setFocusRequest(null), []);
  // A rename ends with its row: a kind switch or a refetch that no longer shows it (ledger F2).
  useEffect(() => {
    if (renaming && !rows.some((r) => r.node.id === renaming.id)) setRenaming(null);
  }, [renaming, rows]);
  // A focus request for a row the settled tree doesn't show is dropped, so it can't steal focus
  // later when the row appears (ledger F41): focus stays where it rests (MASTER §7.3 R6), or goes
  // to "Nueva categoría" instead of the page body (pages/categories.md's last fallback, DEC-57).
  useEffect(() => {
    if (focusRequest && !tree.isFetching && !rows.some((r) => r.node.id === focusRequest.rowKey)) {
      setFocusRequest(null);
      if (document.activeElement === document.body) setFocusNew(true);
    }
  }, [focusRequest, rows, tree.isFetching]);
  useEffect(() => {
    if (!focusNew) return;
    newButton.current?.focus();
    setFocusNew(false);
  }, [focusNew, rows]);

  // A category's name and place show in transactions, budgets and reports; account balances
  // and the app's bootstrap never change with it, so those caches are left alone (X-23).
  const refresh = (options?: { throwOnError: boolean }) =>
    queryClient.invalidateQueries(
      { predicate: (q) => q.queryKey[0] !== accountsKey[0] && q.queryKey[0] !== bootstrapKey[0] },
      options,
    );

  /** Refetches as `refresh` does; done once the tree is back, not the slowest of the others. */
  const refreshTree = () => {
    void refresh();
    return queryClient.refetchQueries({ queryKey: categoryTreeKey, type: "active" }, { cancelRefetch: false });
  };

  // Failures of actions outside a form (MASTER §7.2). NOT_FOUND: another device changed the
  // tree, so it is refetched (ledger F40).
  const actionFailed = (raw: unknown) => {
    if (isNotImplemented(raw)) notAvailableToast(t);
    else toast.error(t(errorCopyKey(ApiError.from(raw).code)));
    if (ApiError.from(raw).code === "NOT_FOUND") void refresh();
  };

  /** A form's write: a NOT_FOUND also refetches, then the form shows the error (ledger F40). */
  const refetchOnNotFound = (raw: unknown): never => {
    if (ApiError.from(raw).code === "NOT_FOUND") void refresh();
    throw raw;
  };

  /** Focus `request` once its row is shown, unless the user has switched kind meanwhile. */
  const requestFocus = (request: TreegridFocus, forKind: CategoryKind) => {
    if (kindNow.current !== forKind) return;
    setFocusRequest(request);
  };

  /** Focus a row once it is shown, or the "Nueva categoría" button when there is none. */
  const focusRowOrNew = (id: string | undefined, forKind: CategoryKind) => {
    if (id) requestFocus({ rowKey: id, col: null }, forKind);
    else if (kindNow.current === forKind) setFocusNew(true);
  };

  /** Whether the user took focus from where the page left it: `from`'s row or its menu button, or
   *  "Nueva categoría" when there is no row (MASTER §7.3 R10). */
  const userMoved = (from: string | undefined) => {
    const active = document.activeElement;
    if (!active || active === document.body) return false;
    if (active.closest('[role="menu"][data-state="closed"]')) return false; // the action's own menu, fading out
    if (from === undefined) return active !== newButton.current;
    const row = active.closest("[data-treegrid-row]");
    return row?.getAttribute("data-treegrid-row") !== from || !active.matches('[data-treegrid-row], [aria-haspopup="menu"]');
  };

  /** Refetches, then moves focus from `from` to `to`, unless the user moved it or the old tree is
   *  still what shows, its reload having failed (MASTER §7.3 R6). */
  const refreshThenFocus = async (from: string | undefined, to: string | undefined, forKind: CategoryKind) => {
    await refreshTree();
    if (queryClient.getQueryState(categoryTreeKey)?.status === "error" || userMoved(from)) return;
    focusRowOrNew(to, forKind);
  };

  /** Expands `id` and every ancestor, so a row placed under it is shown (ledger F9). */
  const reveal = (id: string | null | undefined) => {
    if (!id) return;
    const path = ancestorsOf(nodes, kind, id);
    setCollapsed((c) => new Set([...c].filter((x) => !path.includes(x))));
  };

  const toggle = (id: string, expanded: boolean) =>
    setCollapsed((c) => {
      const next = new Set(c);
      if (expanded) next.delete(id);
      else next.add(id);
      return next;
    });

  const create = async (input: CategoryInput) => {
    const created = await api.category.create(input).catch(refetchOnNotFound);
    closeSaved();
    reveal(input.parentId);
    await refreshThenFocus(openedFrom(), created.id, input.kind);
  };

  /** The row the open dialog was opened from; none for "Nueva categoría", or once that row is gone. */
  const openedFrom = () => {
    const id = dialog === null ? null : dialog.type === "create" ? dialog.parentId : dialog.node.id;
    return rows.find((r) => r.node.id === id)?.node.id;
  };

  /** A cancelled dialog gives focus back to the row it was opened from, else "Nueva categoría",
   *  never the page body (F21). A click outside dismisses on pointerdown, and that press's
   *  mousedown could still move focus to the body: the focus waits for it, as Radix's own
   *  close focus does (F15). */
  const cancelDialog = () => {
    const from = openedFrom();
    const forKind = kind;
    setDialog(null);
    setTimeout(() => focusRowOrNew(from, forKind), 0);
  };

  /** A saved dialog closes and focus rests on what opened it while the tree reloads (MASTER §7.3 R6). */
  const closeSaved = () => {
    // At once, before the tree can answer: focus still in the dialog, or on its way to the opener,
    // would look like the user's own move or be overtaken.
    flushSync(() => {
      setDialog(null);
      focusRowOrNew(openedFrom(), kind);
    });
  };

  const startRename = (node: CategoryNodeDto) => {
    if (renameSaving.current === null) setRenaming({ id: node.id });
  };

  /** Ends the open rename; focus returns to its name cell unless the user put it elsewhere. */
  const endRename = (id: string, refocus: boolean, forKind: CategoryKind = kind) => {
    setRenaming(null);
    if (refocus) requestFocus({ rowKey: id, col: 0 }, forKind);
  };

  const rename = async (node: CategoryNodeDto, name: string, via: "enter" | "blur") => {
    if (renameSaving.current !== null) return;
    renameSaving.current = node.id;
    const forKind = kind;
    // Kind switched or row hidden meanwhile: the rename is no longer on screen (DEC-57).
    const isOpen = () => renamingNow.current?.id === node.id;
    // The text can't change while it is saved (ledger F42).
    setRenaming((r) => (r?.id === node.id ? { ...r, pending: true } : r));
    try {
      await api.category.update({ id: node.id, name });
      // After a blur commit focus is wherever the user put it (budget.md, DEC-57).
      if (isOpen()) endRename(node.id, via === "enter", forKind);
      void refresh();
    } catch (raw) {
      const error = ApiError.from(raw);
      const message = error.code === "VALIDATION" ? (fieldMessage(t, error.fields?.name) ?? t(errorCopyKey(error.code))) : null;
      // A dialog opened by the click that committed it holds focus: the input can't take it back,
      // so the rename closes and the failure is said as a toast (DEC-57).
      if (message !== null && isOpen() && dialogNow.current === null) {
        setRenaming({ id: node.id, error: message, announce: via === "enter", attempt: ++renameAttempt.current });
        return;
      }
      if (isOpen()) endRename(node.id, via === "enter", forKind);
      // The rename is no longer on screen: the failure is still said (MASTER §7.2).
      if (message !== null) toast.error(message);
      else actionFailed(raw);
    } finally {
      renameSaving.current = null;
    }
  };

  const reorder = async (node: CategoryNodeDto, direction: "up" | "down") => {
    const updates = queryClient.getQueryState(categoryTreeKey)?.dataUpdateCount ?? 0;
    if (movePending.current || (movedAt.current !== null && updates <= movedAt.current)) return;
    const target = moveTarget(nodes, kind, node.id, direction, showArchived);
    if (!target) return;
    movePending.current = true;
    setMoved(null);
    try {
      await api.category.move({ id: node.id, parentId: target.parentId, index: target.index });
      movedAt.current = queryClient.getQueryState(categoryTreeKey)?.dataUpdateCount ?? 0;
      setMoved({ name: node.name, n: target.position, m: target.of });
      // A failed refetch blocks the next move until one succeeds, so it is said (DEC-57).
      await refresh({ throwOnError: true });
    } catch (raw) {
      actionFailed(raw);
    } finally {
      movePending.current = false;
    }
  };

  const move = async (input: CategoryMoveInput) => {
    const forKind = kind;
    await api.category.move(input).catch(refetchOnNotFound);
    closeSaved();
    reveal(input.parentId);
    await refreshThenFocus(input.id, input.id, forKind);
  };

  // Undoing an archive adds rows above the focused one: it is brought back into view.
  const revealFocused = useRef(false);
  useEffect(() => {
    if (!revealFocused.current) return;
    revealFocused.current = false;
    document.activeElement?.closest("[role=treegrid] [role=row]")?.scrollIntoView?.({ block: "nearest" });
  }, [rows]);
  const setArchived = async (id: string, archived: boolean) => {
    await api.category.archive({ id, archived });
    revealFocused.current = true;
    await refresh();
  };

  const archive = async (node: CategoryNodeDto, archived: boolean) => {
    const forKind = kind;
    // Where focus goes if the row disappears (archived rows hidden).
    const after = archived && !showArchived ? neighbour(rows, node.id, "next") : undefined;
    try {
      await api.category.archive({ id: node.id, archived });
    } catch (raw) {
      actionFailed(raw);
      return;
    }
    if (archived) {
      undoToast(
        t(node.children.length > 0 ? "categories.archivedTreeToast" : "categories.archivedToast"),
        t("categories.undo"),
        () => void setArchived(node.id, false).catch(actionFailed),
      );
    }
    if (archived && !showArchived) await refreshThenFocus(node.id, after, forKind);
    else await refresh();
  };

  const remove = async (node: CategoryNodeDto, mergeIntoId: string | null) => {
    const forKind = kind;
    const after = neighbour(rows, node.id, "previous");
    try {
      await api.category.delete({ id: node.id, mergeIntoId });
    } catch (raw) {
      // Already gone (another device): nothing to fix in the form; close and catch up. A gone
      // merge target names its field: the form says so under "Mover a" (ledger F34).
      const error = ApiError.from(raw);
      if (error.code !== "NOT_FOUND" || error.fields?.mergeIntoId) refetchOnNotFound(raw);
      closeSaved();
      actionFailed(raw);
      await refreshThenFocus(node.id, after, forKind);
      return;
    }
    closeSaved();
    toast(t("categories.deletedToast"));
    await refreshThenFocus(node.id, after, forKind);
  };

  const parentOf = (id: string) => rows.find((r) => r.node.id === id)?.parent?.id ?? null;

  return (
    <GridPage>
      <header className="flex h-11 items-center gap-3">
        <PageTitle takeLostFocus>{t("categories.title")}</PageTitle>
        <ToggleGroup
          type="single"
          variant="outline"
          aria-label={t("categories.kindLabel")}
          value={kind}
          // Clicking the active item reports "": a kind is always selected.
          onValueChange={(v) => {
            if (v !== "expense" && v !== "income") return;
            setKind(v);
            setFocusRequest(null); // a request for a row of the other kind never lands (ledger F9)
          }}
          className="ml-auto"
        >
          <ToggleGroupItem value="expense">{t("categories.expense")}</ToggleGroupItem>
          <ToggleGroupItem value="income">{t("categories.income")}</ToggleGroupItem>
        </ToggleGroup>
        <Button asChild variant="outline">
          <Link to="/rules">{t("rules.open")}</Link>
        </Button>
        <Button ref={newButton} onClick={() => setDialog({ type: "create", parentId: null })} disabled={notAvailable || !tree.data}>
          <Plus aria-hidden />
          {t("categories.new")}
        </Button>
      </header>
      {/* A grid page (MASTER §5, DEC-48): the card fits its rows and shrinks to the window, the tree
          scrolls in its GridRegion, and "Mostrar archivadas" stays right under the card. */}
      <div className="flex min-h-0 max-w-[720px] flex-1 flex-col gap-2">
        <Card className="flex min-h-0 flex-col gap-0 rounded-lg p-1 shadow-none" aria-busy={tree.isPending || undefined}>
          {notAvailable ? (
            <NotAvailable className="justify-center p-8" />
          ) : tree.isPending ? (
            <p className="text-muted-foreground p-3 text-sm">{t("shell.loading")}</p>
          ) : tree.isError && !tree.data ? (
            <div className="p-3">
              <LoadError focusTitle error={tree.error} onRetry={() => void tree.refetch()} />
            </div>
          ) : rows.length === 0 ? (
            <StateBlock
              className="border-0"
              icon={Inbox}
              title={t(kind === "income" ? "categories.emptyIncome" : "categories.emptyExpense")}
              body=""
            />
          ) : (
            <CategoryTree
              rows={rows}
              renaming={renaming}
              focusRequest={focusRequest}
              onFocused={onFocused}
              onToggle={toggle}
              onAdd={(node) => setDialog({ type: "create", parentId: node.id })}
              onStartRename={startRename}
              onRename={(node, name, via) => void rename(node, name, via)}
              onCancelRename={(refocus) => renaming && endRename(renaming.id, refocus)}
              onReorder={(node, direction) => void reorder(node, direction)}
              onMove={(node) => setDialog({ type: "move", node, parentId: parentOf(node.id) })}
              onArchive={(node, archived) => void archive(node, archived)}
              onDelete={(node) => setDialog({ type: "delete", node })}
            />
          )}
        </Card>
        <Button
          variant="ghost"
          size="sm"
          className="self-end"
          onClick={() => setShowArchived((s) => !s)}
        >
          {t(showArchived ? "categories.hideArchived" : "categories.showArchived")}
        </Button>
      </div>
      <div aria-live="polite" className="sr-only">
        {moved && t("categories.position", moved)}
      </div>
      {dialog?.type === "create" && (
        <CreateCategoryDialog
          kind={kind}
          parents={parentOptions(nodes, kind)}
          parentId={dialog.parentId}
          onOpenChange={(open) => !open && cancelDialog()}
          onSubmit={create}
        />
      )}
      {dialog?.type === "move" && (
        <MoveCategoryDialog
          tree={nodes}
          kind={kind}
          node={dialog.node}
          parentId={dialog.parentId}
          showArchived={showArchived}
          onOpenChange={(open) => !open && cancelDialog()}
          onSubmit={move}
        />
      )}
      {dialog?.type === "delete" && (
        <DeleteCategoryDialog
          node={dialog.node}
          targets={parentOptions(nodes, kind, dialog.node.id)}
          onOpenChange={(open) => !open && cancelDialog()}
          onSubmit={(mergeIntoId) => remove(dialog.node, mergeIntoId)}
        />
      )}
    </GridPage>
  );
}
