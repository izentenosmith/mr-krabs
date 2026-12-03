import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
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

import { ErrorAlert } from "@/components/ErrorAlert";
import { NotAvailable } from "@/components/NotAvailable";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { Button } from "@/components/ui/button";
import { GridPage } from "@/components/treegrid/GridRegion";
import { Card } from "@/components/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";
import { bootstrapKey } from "@/features/shell/bootstrap";
import { StateBlock } from "@/features/transactions/StateBlock";
import { errorCopyKey, fieldMessage, isNotImplemented } from "@/lib/api-errors";

import { CategoryTree, type Renaming } from "./CategoryTree";
import { CreateCategoryDialog } from "./CreateCategoryDialog";
import { DeleteCategoryDialog } from "./DeleteCategoryDialog";
import { MoveCategoryDialog } from "./MoveCategoryDialog";
import { ancestorsOf, moveTarget, parentOptions, visibleRows, type TreeRow } from "./tree";
import type { TreegridFocus } from "@/components/treegrid/useTreegridKeyboard";

const UNDO_MS = 8000; // MASTER §7.2 undo toast
const NO_NODES: CategoryNodeDto[] = [];

/** Both kinds' trees: the page filters for display only, so it sees every sibling Rust orders. */
export const categoryTreeKey = ["categories", "tree", "all"] as const;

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
  const tree = useQuery({ queryKey: categoryTreeKey, queryFn: () => api.category.tree({}) });
  const nodes = tree.data ?? NO_NODES;
  const [kind, setKind] = useState<CategoryKind>("expense");
  const [showArchived, setShowArchived] = useState(false);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const [renaming, setRenaming] = useState<Renaming | null>(null);
  const [focusRequest, setFocusRequest] = useState<TreegridFocus | null>(null);
  const [announcement, setAnnouncement] = useState("");
  // "Nueva categoría" takes focus once the tree has re-rendered without the removed rows, so
  // nothing unmounting with them (a row's menu restoring focus to its trigger) takes it back.
  const [focusNew, setFocusNew] = useState(false);
  const newButton = useRef<HTMLButtonElement>(null);
  const renamePending = useRef(false);
  // One keyboard move at a time: the next one is computed from the refetched tree (ledger F4).
  const movePending = useRef(false);
  const renameAttempt = useRef(0);
  const rows = useMemo(() => visibleRows(nodes, kind, { showArchived, collapsed }), [nodes, kind, showArchived, collapsed]);
  const notAvailable = tree.isError && isNotImplemented(tree.error);
  const onFocused = useCallback(() => setFocusRequest(null), []);
  // A rename ends with its row: a kind switch or a refetch that no longer shows it (ledger F2).
  useEffect(() => {
    if (renaming && !rows.some((r) => r.node.id === renaming.id)) setRenaming(null);
  }, [renaming, rows]);
  useEffect(() => {
    if (!focusNew) return;
    newButton.current?.focus();
    setFocusNew(false);
  }, [focusNew, rows]);

  // A category's name and place show in transactions, budgets and reports; account balances
  // and the app's bootstrap never change with it, so those caches are left alone (X-23).
  const refresh = () =>
    queryClient.invalidateQueries({ predicate: (q) => q.queryKey[0] !== accountsKey[0] && q.queryKey[0] !== bootstrapKey[0] });

  // Failures of actions outside a form (MASTER §7.2).
  const actionFailed = (raw: unknown) => {
    if (isNotImplemented(raw)) notAvailableToast(t);
    else toast.error(t(errorCopyKey(ApiError.from(raw).code)));
  };

  /** Focus a row once it is shown, or the "Nueva categoría" button when there is none. */
  const focusRowOrNew = (id: string | undefined) => {
    if (id) setFocusRequest({ rowKey: id, col: null });
    else setFocusNew(true);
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
    const created = await api.category.create(input);
    setDialog(null);
    reveal(input.parentId);
    setFocusRequest({ rowKey: created.id, col: null });
    await refresh();
  };

  const rename = async (node: CategoryNodeDto, name: string, via: "enter" | "blur") => {
    if (renamePending.current) return;
    renamePending.current = true;
    try {
      await api.category.update({ id: node.id, name });
      setRenaming(null);
      setFocusRequest({ rowKey: node.id, col: 0 });
      void refresh();
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code === "VALIDATION") {
        const message = fieldMessage(t, error.fields?.name) ?? t(errorCopyKey(error.code));
        setRenaming({ id: node.id, error: message, announce: via === "enter", attempt: ++renameAttempt.current });
      } else {
        setRenaming(null);
        setFocusRequest({ rowKey: node.id, col: 0 });
        actionFailed(raw);
      }
    } finally {
      renamePending.current = false;
    }
  };

  const reorder = async (node: CategoryNodeDto, direction: "up" | "down") => {
    if (movePending.current) return;
    const target = moveTarget(nodes, kind, node.id, direction, showArchived);
    if (!target) return;
    movePending.current = true;
    setAnnouncement("");
    try {
      await api.category.move({ id: node.id, parentId: target.parentId, index: target.index });
      setAnnouncement(t("categories.position", { name: node.name, n: target.position, m: target.of }));
      await refresh();
    } catch (raw) {
      actionFailed(raw);
    } finally {
      movePending.current = false;
    }
  };

  const move = async (input: CategoryMoveInput) => {
    await api.category.move(input);
    setDialog(null);
    reveal(input.parentId);
    setFocusRequest({ rowKey: input.id, col: null });
    await refresh();
  };

  const setArchived = async (id: string, archived: boolean) => {
    await api.category.archive({ id, archived });
    await refresh();
  };

  const archive = async (node: CategoryNodeDto, archived: boolean) => {
    // Where focus goes if the row disappears (archived rows hidden).
    const after = archived && !showArchived ? neighbour(rows, node.id, "next") : undefined;
    try {
      await api.category.archive({ id: node.id, archived });
    } catch (raw) {
      actionFailed(raw);
      return;
    }
    if (archived) {
      toast(t(node.children.length > 0 ? "categories.archivedTreeToast" : "categories.archivedToast"), {
        duration: UNDO_MS,
        action: {
          label: t("categories.undo"),
          onClick: () => void setArchived(node.id, false).catch(actionFailed),
        },
      });
    }
    await refresh();
    if (archived && !showArchived) focusRowOrNew(after);
  };

  const remove = async (node: CategoryNodeDto, mergeIntoId: string | null) => {
    const after = neighbour(rows, node.id, "previous");
    try {
      await api.category.delete({ id: node.id, mergeIntoId });
    } catch (raw) {
      // Already gone (another device): nothing to fix in the form; close and catch up.
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
      setDialog(null);
      actionFailed(raw);
      await refresh();
      return;
    }
    setDialog(null);
    toast(t("categories.deletedToast"));
    await refresh();
    focusRowOrNew(after);
  };

  const parentOf = (id: string) => rows.find((r) => r.node.id === id)?.parent?.id ?? null;

  return (
    <GridPage>
      <header className="flex h-11 items-center gap-3">
        <h2 className="text-xl font-semibold">{t("categories.title")}</h2>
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
            <div className="flex flex-col items-start gap-3 p-3">
              <ErrorAlert>
                <p>{t(errorCopyKey(ApiError.from(tree.error).code))}</p>
              </ErrorAlert>
              <Button variant="outline" onClick={() => void tree.refetch()}>
                {t("shell.retry")}
              </Button>
            </div>
          ) : rows.length === 0 ? (
            <StateBlock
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
              onStartRename={(node) => setRenaming({ id: node.id })}
              onRename={(node, name, via) => void rename(node, name, via)}
              onCancelRename={() => {
                const id = renaming?.id;
                setRenaming(null);
                if (id) setFocusRequest({ rowKey: id, col: 0 });
              }}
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
          aria-pressed={showArchived}
          onClick={() => setShowArchived((s) => !s)}
        >
          {t(showArchived ? "categories.hideArchived" : "categories.showArchived")}
        </Button>
      </div>
      <div aria-live="polite" className="sr-only">
        {announcement}
      </div>
      {dialog?.type === "create" && (
        <CreateCategoryDialog
          kind={kind}
          parents={parentOptions(nodes, kind)}
          parentId={dialog.parentId}
          onOpenChange={(open) => !open && setDialog(null)}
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
          onOpenChange={(open) => !open && setDialog(null)}
          onSubmit={move}
        />
      )}
      {dialog?.type === "delete" && (
        <DeleteCategoryDialog
          node={dialog.node}
          targets={parentOptions(nodes, kind, dialog.node.id)}
          onOpenChange={(open) => !open && setDialog(null)}
          onSubmit={(mergeIntoId) => remove(dialog.node, mergeIntoId)}
        />
      )}
    </GridPage>
  );
}
