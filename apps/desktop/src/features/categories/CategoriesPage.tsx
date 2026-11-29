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
import { Card } from "@/components/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { accountsKey } from "@/features/accounts/AccountsSidebarContainer";
import { StateBlock } from "@/features/transactions/StateBlock";
import { errorCopyKey, fieldMessage, isNotImplemented } from "@/lib/api-errors";

import { CategoryTree, type Renaming } from "./CategoryTree";
import { CreateCategoryDialog } from "./CreateCategoryDialog";
import { DeleteCategoryDialog } from "./DeleteCategoryDialog";
import { MoveCategoryDialog } from "./MoveCategoryDialog";
import { moveTarget, parentOptions, visibleRows, type TreeRow } from "./tree";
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
  const rows = useMemo(() => visibleRows(nodes, kind, { showArchived, collapsed }), [nodes, kind, showArchived, collapsed]);
  const notAvailable = tree.isError && isNotImplemented(tree.error);
  const onFocused = useCallback(() => setFocusRequest(null), []);
  useEffect(() => {
    if (!focusNew) return;
    newButton.current?.focus();
    setFocusNew(false);
  }, [focusNew, rows]);

  // A category's name and place show in transactions, budgets and reports; balances never
  // change with it, so the accounts cache is the one left alone (X-23).
  const refresh = () => queryClient.invalidateQueries({ predicate: (q) => q.queryKey[0] !== accountsKey[0] });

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
    if (input.parentId) toggle(input.parentId, true);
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
        setRenaming({ id: node.id, error: message, announce: via === "enter" });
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
    const target = moveTarget(nodes, kind, node.id, direction, showArchived);
    if (!target) return;
    setAnnouncement("");
    try {
      await api.category.move({ id: node.id, parentId: target.parentId, index: target.index });
    } catch (raw) {
      actionFailed(raw);
      return;
    }
    setAnnouncement(t("categories.position", { name: node.name, n: target.position, m: target.of }));
    void refresh();
  };

  const move = async (input: CategoryMoveInput) => {
    await api.category.move(input);
    setDialog(null);
    if (input.parentId) toggle(input.parentId, true);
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
    await api.category.delete({ id: node.id, mergeIntoId });
    setDialog(null);
    toast(t("categories.deletedToast"));
    await refresh();
    focusRowOrNew(after);
  };

  const parentOf = (id: string) => rows.find((r) => r.node.id === id)?.parent?.id ?? null;

  return (
    <section className="flex min-h-0 flex-1 flex-col gap-4">
      <header className="flex h-11 items-center gap-3">
        <h2 className="text-xl font-semibold">{t("categories.title")}</h2>
        <ToggleGroup
          type="single"
          variant="outline"
          aria-label={t("categories.kindLabel")}
          value={kind}
          // Clicking the active item reports "": a kind is always selected.
          onValueChange={(v) => (v === "expense" || v === "income") && setKind(v)}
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
      <div className="flex max-w-[720px] flex-col gap-2">
        <Card className="gap-0 rounded-lg p-1 shadow-none" aria-busy={tree.isPending || undefined}>
          {notAvailable ? (
            <NotAvailable className="justify-center p-8" />
          ) : tree.isPending ? (
            <p className="text-muted-foreground p-3 text-sm">{t("shell.loading")}</p>
          ) : tree.isError ? (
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
    </section>
  );
}
