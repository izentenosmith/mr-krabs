import { Fragment, useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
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
import { MENU_TRIGGER_KEYS, useTreegridKeyboard, type TreegridFocus } from "@/components/treegrid/useTreegridKeyboard";

/** An inline rename in progress; `error` is the field message, already translated. */
export interface Renaming {
  id: string;
  error?: string;
  /** The error came from an Enter commit with focus never leaving the input (MASTER §7.2). */
  announce?: boolean;
  /** Bumped by every failed commit, so a repeated message shows again (ledger F3). */
  attempt?: number;
}

export interface CategoryTreeProps {
  rows: TreeRow[];
  renaming: Renaming | null;
  /** Focus to move to once that row is shown (after a refetch); cleared with `onFocused`. */
  focusRequest: TreegridFocus | null;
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

/** Cells: name, new subcategory, rename, more actions; an archived row has no Plus or Pencil. */
const cellsOf = (row: TreeRow) => [true, !row.archived, !row.archived, true];

type Kb = ReturnType<typeof useTreegridKeyboard>;

const ROW = 36; // MASTER §4: rows are a fixed 36px, so they are not measured
const VIRTUALIZE_ABOVE = 50; // MASTER §7: lists over 50 rows are virtualized

/** A plain button in a one-widget cell keeps its own activation keys (Q-ui-categories-5). */
const BUTTON_KEYS = ["Enter", " "] as const;

/** The category treegrid (pages/categories.md "The tree"). Presentational. */
export function CategoryTree(props: CategoryTreeProps) {
  const { rows, renaming, focusRequest, onFocused, onToggle } = props;
  const { t } = useTranslation();
  const byId = new Map(rows.map((r) => [r.node.id, r]));

  const onKey = (e: KeyboardEvent, at: TreegridFocus) => {
    const row = byId.get(at.rowKey);
    if (!row) return false;
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown") && (at.col === null || at.col === 0)) {
      e.preventDefault();
      e.stopPropagation();
      // Archived rows have no move action (pages/categories.md; ledger F10).
      if (!row.archived) props.onReorder(row.node, e.key === "ArrowUp" ? "up" : "down");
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

  // Virtualized like the kit's ReportGrid: only a window of rows is rendered, and the keyboard
  // hook scrolls an off-window row in before focusing it.
  const scrollRef = useRef<HTMLDivElement>(null);
  /** Index of the roving tab stop's row, kept rendered wherever the window is. */
  const pinned = useRef(-1);
  const virtual = rows.length > VIRTUALIZE_ABOVE;
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW,
    overscan: 10,
    enabled: virtual,
    // The region's current size, so the first virtual render (crossing 50 rows) already has a
    // window and doesn't unmount every row for one frame (kit F42).
    initialRect: { width: 0, height: scrollRef.current?.clientHeight ?? 0 },
    // The tab stop's row stays rendered, so the tree always has its one tab stop and a focused
    // row is never unmounted by scrolling (kit F1, F3).
    rangeExtractor: (range) => {
      const indexes = defaultRangeExtractor(range);
      const pin = pinned.current;
      if (pin < 0 || pin >= rows.length || indexes.includes(pin)) return indexes;
      return [...indexes, pin].sort((a, b) => a - b);
    },
  });

  const kb = useTreegridKeyboard({
    rows: rows.map((r) => ({
      key: r.node.id,
      level: r.level,
      parentKey: r.parent?.id,
      expanded: r.hasChildren ? r.expanded : undefined,
      cells: cellsOf(r),
    })),
    onToggle,
    onKey,
    suspended: renaming !== null,
    scrollToRow: (index) => {
      if (virtual && index >= 0 && index < rows.length) virtualizer.scrollToIndex(index);
    },
  });

  pinned.current = kb.stop ? rows.findIndex((r) => r.node.id === kb.stop?.rowKey) : -1;

  // Focus requested by the page lands once its row is shown (after a refetch).
  const { setFocus } = kb;
  useEffect(() => {
    if (focusRequest && rows.some((r) => r.node.id === focusRequest.rowKey)) {
      setFocus(focusRequest, { dom: true });
      onFocused();
    }
  }, [focusRequest, rows, setFocus, onFocused]);

  const items = virtual ? virtualizer.getVirtualItems() : [];
  const shown = virtual ? items.map((item) => ({ row: rows[item.index]!, index: item.index })) : rows.map((row, index) => ({ row, index }));
  const padTop = virtual ? (items[0]?.start ?? 0) : 0;
  const padBottom = virtual ? virtualizer.getTotalSize() - (items.at(-1)?.end ?? 0) : 0;
  /** Height between a shown row and the one before it: non-zero only around the pinned row. */
  const gapBefore = (i: number) => (virtual ? items[i]!.start - items[i - 1]!.end : 0);

  return (
    <div ref={scrollRef} data-treegrid-scroll className="min-h-0 overflow-auto">
      <div role="treegrid" aria-label={t("categories.title")} aria-rowcount={rows.length} className="flex flex-col" {...kb.gridProps}>
        {padTop > 0 && <div aria-hidden style={{ height: padTop }} />}
        {shown.map(({ row, index }, i) => (
          <Fragment key={row.node.id}>
          {i > 0 && gapBefore(i) > 0 && <div aria-hidden style={{ height: gapBefore(i) }} />}
          <Row
            row={row}
            rowIndex={index + 1}
            {...props}
            renaming={renaming?.id === row.node.id ? renaming : null}
            editing={renaming !== null}
            kb={kb}
          />
          </Fragment>
        ))}
        {padBottom > 0 && <div aria-hidden style={{ height: padBottom }} />}
      </div>
    </div>
  );
}

function Row({
  row,
  rowIndex,
  renaming,
  editing,
  kb,
  onToggle,
  onAdd,
  onStartRename,
  onRename,
  onCancelRename,
  onMove,
  onArchive,
  onDelete,
}: CategoryTreeProps & { row: TreeRow; rowIndex: number; renaming: Renaming | null; editing: boolean; kb: Kb }) {
  const { t } = useTranslation();
  const { node, level, archived } = row;
  const id = node.id;
  const name = node.name;
  const cellClass = "flex w-9 shrink-0 items-center justify-center";
  const hover = "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100";
  return (
    <div
      role="row"
      {...kb.rowProps(id)}
      // While a rename is open its input is the grid's one tab stop (ledger F18).
      tabIndex={editing ? -1 : kb.rowProps(id).tabIndex}
      aria-rowindex={rowIndex}
      aria-level={level}
      aria-posinset={row.posinset}
      aria-setsize={row.setsize}
      aria-expanded={row.hasChildren ? row.expanded : undefined}
      className="group hover:bg-accent/50 focus-visible:ring-ring/50 flex h-9 items-center rounded-md text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-inset"
    >
      <div
        role="rowheader"
        {...kb.cellProps(id, 0)}
        tabIndex={renaming ? undefined : editing ? -1 : kb.cellProps(id, 0).tabIndex}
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
            {...kb.cellProps(id, 1, { widgetKeys: BUTTON_KEYS })}
            tabIndex={editing ? -1 : kb.cellProps(id, 1).tabIndex}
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
            {...kb.cellProps(id, 2, { widgetKeys: BUTTON_KEYS })}
            tabIndex={editing ? -1 : kb.cellProps(id, 2).tabIndex}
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
              {...kb.cellProps(id, 3, { widgetKeys: MENU_TRIGGER_KEYS })}
            tabIndex={editing ? -1 : kb.cellProps(id, 3).tabIndex}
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
  // The popover closes when the text changes and returns with the next failed commit; the
  // input keeps focus on VALIDATION, also when a blur committed it (MASTER §7.2).
  const error = edited ? undefined : renaming.error;
  useEffect(() => {
    if (renaming.attempt === undefined) return;
    setEdited(false);
    ref.current?.focus();
  }, [renaming.attempt]);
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
