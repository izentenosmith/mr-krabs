import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ArchiveIcon, ChevronDownIcon, ChevronRightIcon, CircleAlertIcon, MoreHorizontalIcon, PencilIcon, PlusIcon } from "lucide-react";
import type { CategoryNodeDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

import type { TreeRow } from "./tree";
import { useTreegridNav, type Active } from "./useTreegridNav";

/** An inline rename in progress; `error` is the field message, already translated. */
export interface Renaming {
  id: string;
  error?: string;
  /** The error came from an Enter commit with focus never leaving the input (MASTER §7.2). */
  announce?: boolean;
}

export interface CategoryTreeProps {
  rows: TreeRow[];
  renaming: Renaming | null;
  /** Focus to move to once that row is shown (after a refetch); cleared with `onFocused`. */
  focusRequest: Active | null;
  onFocused: () => void;
  onToggle: (id: string, expanded: boolean) => void;
  onAdd: (node: CategoryNodeDto) => void;
  onStartRename: (node: CategoryNodeDto) => void;
  onRename: (node: CategoryNodeDto, name: string, via: "enter" | "blur") => void;
  onCancelRename: () => void;
  onReorder: (node: CategoryNodeDto, direction: "up" | "down") => void;
  onMove: (node: CategoryNodeDto) => void;
  onArchive: (node: CategoryNodeDto, archived: boolean) => void;
  onDelete: (node: CategoryNodeDto) => void;
}

const COLS = 4; // name, new subcategory, rename, more actions

/** The category treegrid (pages/categories.md "The tree"). Presentational. */
export function CategoryTree(props: CategoryTreeProps) {
  const { rows, renaming, focusRequest, onFocused, onToggle } = props;
  const { t } = useTranslation();
  const byId = new Map(rows.map((r) => [r.node.id, r]));

  const onKey = (e: KeyboardEvent, at: Active) => {
    const row = byId.get(at.row);
    if (!row) return false;
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown") && (at.col === null || at.col === 0)) {
      e.preventDefault();
      e.stopPropagation();
      props.onReorder(row.node, e.key === "ArrowUp" ? "up" : "down");
      return true;
    }
    if (e.key === "Enter" && at.col === 0) {
      e.preventDefault();
      e.stopPropagation();
      if (!row.archived) props.onStartRename(row.node);
      return true;
    }
    return false;
  };

  const nav = useTreegridNav({
    rows: rows.map((r) => ({
      id: r.node.id,
      level: r.level,
      parentId: r.parent?.id ?? null,
      hasChildren: r.hasChildren,
      expanded: r.expanded,
    })),
    cols: COLS,
    onToggle,
    onKey,
  });

  // Focus requested by the page lands once its row exists (after a refetch).
  const { focus } = nav;
  useEffect(() => {
    if (focusRequest && focus(focusRequest)) onFocused();
  }, [focusRequest, rows, focus, onFocused]);

  return (
    <div ref={nav.gridRef} role="treegrid" aria-label={t("categories.title")} className="flex flex-col" {...nav.gridProps}>
      {rows.map((row) => (
        <Row key={row.node.id} row={row} {...props} renaming={renaming?.id === row.node.id ? renaming : null} tabIndex={nav.tabIndex} />
      ))}
    </div>
  );
}

function Row({
  row,
  renaming,
  tabIndex,
  onToggle,
  onAdd,
  onStartRename,
  onRename,
  onCancelRename,
  onMove,
  onArchive,
  onDelete,
}: CategoryTreeProps & { row: TreeRow; renaming: Renaming | null; tabIndex: (row: string, col: number | null) => number }) {
  const { t } = useTranslation();
  const { node, level, archived } = row;
  const id = node.id;
  const name = node.name;
  const cellClass = "flex w-9 shrink-0 items-center justify-center";
  const hover = "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100";
  return (
    <div
      role="row"
      data-row={id}
      tabIndex={tabIndex(id, null)}
      aria-level={level}
      aria-posinset={row.posinset}
      aria-setsize={row.setsize}
      aria-expanded={row.hasChildren ? row.expanded : undefined}
      className="group hover:bg-accent/50 focus-visible:ring-ring/50 flex h-9 items-center rounded-md text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-inset"
    >
      <div
        role="rowheader"
        data-row={id}
        data-col={0}
        tabIndex={renaming ? undefined : tabIndex(id, 0)}
        title={name}
        className="focus-visible:ring-ring/50 relative flex min-w-60 flex-1 items-center gap-1 self-stretch rounded-md outline-none focus-visible:ring-[3px] focus-visible:ring-inset"
        style={{ paddingLeft: 12 + 16 * (level - 1) }}
      >
        <span
          aria-hidden
          className="text-muted-foreground flex size-4 shrink-0 cursor-pointer items-center"
          onClick={() => row.hasChildren && onToggle(id, !row.expanded)}
        >
          {row.hasChildren && (row.expanded ? <ChevronDownIcon className="size-4" /> : <ChevronRightIcon className="size-4" />)}
        </span>
        {renaming ? (
          <RenameInput
            node={node}
            renaming={renaming}
            onCommit={(value, via) => (value === name ? onCancelRename() : onRename(node, value, via))}
            onCancel={onCancelRename}
          />
        ) : (
          <span className={cn("flex min-w-0 items-center gap-1.5", archived && "text-muted-foreground")}>
            <span className="truncate">{name}</span>
            {archived && (
              <>
                <ArchiveIcon aria-hidden className="size-3.5 shrink-0" />
                <span className="sr-only"> {t("categories.archived")}</span>
              </>
            )}
          </span>
        )}
      </div>
      <div role="gridcell" className={cellClass}>
        {!archived && (
          <Button
            variant="ghost"
            size="icon"
            className={cn("size-7", hover)}
            data-row={id}
            data-col={1}
            tabIndex={tabIndex(id, 1)}
            aria-label={t("categories.newSub", { name })}
            onClick={() => onAdd(node)}
          >
            <PlusIcon aria-hidden />
          </Button>
        )}
      </div>
      <div role="gridcell" className={cellClass}>
        {!archived && (
          <Button
            variant="ghost"
            size="icon"
            className={cn("size-7", hover)}
            data-row={id}
            data-col={2}
            tabIndex={tabIndex(id, 2)}
            aria-label={t("categories.rename", { name })}
            onClick={() => onStartRename(node)}
          >
            <PencilIcon aria-hidden />
          </Button>
        )}
      </div>
      <div role="gridcell" className={cellClass}>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              className={cn("size-7", hover, "data-[state=open]:opacity-100")}
              data-row={id}
              data-col={3}
              tabIndex={tabIndex(id, 3)}
              aria-label={t("categories.more", { name })}
            >
              <MoreHorizontalIcon aria-hidden />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {!archived ? (
              <>
                <DropdownMenuItem onSelect={() => onMove(node)}>{t("categories.move")}</DropdownMenuItem>
                <DropdownMenuItem onSelect={() => onArchive(node, true)}>{t("categories.archive")}</DropdownMenuItem>
              </>
            ) : row.archivedThrough ? (
              <DropdownMenuItem onSelect={() => onArchive(row.archivedThrough!, false)}>
                {t("categories.unarchiveAncestor", { name: row.archivedThrough.name })}
              </DropdownMenuItem>
            ) : (
              <DropdownMenuItem onSelect={() => onArchive(node, false)}>{t("categories.unarchive")}</DropdownMenuItem>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onSelect={() => onDelete(node)}>
              {t("categories.delete")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
  );
}

/** Inline rename (`h-8`, text selected): Enter or blur saves, Esc cancels (pages/categories.md). */
function RenameInput({
  node,
  renaming,
  onCommit,
  onCancel,
}: {
  node: CategoryNodeDto;
  renaming: Renaming;
  onCommit: (value: string, via: "enter" | "blur") => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState(node.name);
  const [edited, setEdited] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  const errorId = useId();
  const done = useRef(false);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  // The popover closes when the text changes (MASTER §7.2).
  const error = edited ? undefined : renaming.error;
  useEffect(() => setEdited(false), [renaming.error]);
  return (
    <div className="relative flex-1">
      <input
        ref={ref}
        value={value}
        aria-label={t("categories.rename", { name: node.name })}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
        className="border-input focus-visible:ring-ring/50 aria-invalid:border-destructive h-8 w-full rounded-md border bg-transparent px-2 text-sm outline-none focus-visible:ring-[3px]"
        onChange={(e) => {
          setValue(e.target.value);
          setEdited(true);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            onCommit(value, "enter");
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            done.current = true;
            onCancel();
          }
        }}
        onBlur={() => {
          if (!done.current) onCommit(value, "blur");
        }}
      />
      {error && (
        <div
          id={errorId}
          role={renaming.announce ? "alert" : undefined}
          className="bg-popover text-destructive absolute top-full left-0 z-40 mt-1 flex items-center gap-1 rounded-md border px-2 py-1 text-xs shadow-md"
        >
          <CircleAlertIcon aria-hidden className="size-3.5 shrink-0" />
          {error}
        </div>
      )}
    </div>
  );
}
