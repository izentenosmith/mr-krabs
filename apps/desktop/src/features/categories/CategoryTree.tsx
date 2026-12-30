import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ArchiveIcon, ChevronDownIcon, ChevronRightIcon, CircleAlertIcon, MoreHorizontalIcon, PencilIcon, PlusIcon } from "lucide-react";
import type { CategoryNodeDto } from "@mr-krabs/api-client";

import { Button } from "@/components/ui/button";
import { CUT_ROW, CutText } from "@/components/CutText";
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
import { GridRegion } from "@/components/treegrid/GridRegion";
import { useTreegridVirtualRows } from "@/components/treegrid/useTreegridVirtualRows";
import { ROW_RING_STYLE, rowRing } from "@/components/treegrid/rowRing";

/** An inline rename in progress; `error` is the field message, already translated. */
export interface Renaming {
  id: string;
  error?: string;
  /** The error came from an Enter commit with focus never leaving the input (MASTER §7.2). */
  announce?: boolean;
  /** Bumped by every failed commit, so a repeated message shows again (ledger F3). */
  attempt?: number;
  /** The text is being saved: it can't change until the answer (ledger F42). */
  pending?: boolean;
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
  /** Ends the rename unsent; `refocus` is false when focus left the input for elsewhere. */
  onCancelRename: (refocus: boolean) => void;
  onReorder: (node: CategoryNodeDto, direction: "up" | "down") => void;
  onMove: (node: CategoryNodeDto) => void;
  onArchive: (node: CategoryNodeDto, archived: boolean) => void;
  onDelete: (node: CategoryNodeDto) => void;
}

/** Cells: name, new subcategory, rename, more actions; an archived row has no Plus or Pencil. */
const cellsOf = (row: TreeRow) => [true, !row.archived, !row.archived, true];

type Kb = ReturnType<typeof useTreegridKeyboard>;

/** A plain button in a one-widget cell keeps its own activation keys (Q-ui-categories-5). */
const BUTTON_KEYS = ["Enter", " "] as const;

/** The category treegrid (pages/categories.md "The tree"). Presentational. */
export function CategoryTree(props: CategoryTreeProps) {
  const { rows, renaming, focusRequest, onFocused, onToggle } = props;
  const { t } = useTranslation();
  const byId = useMemo(() => new Map(rows.map((r) => [r.node.id, r])), [rows]);
  // The kit's model keeps its identity while the rows do, so its refocus effect runs only when
  // they change, as in ReportGrid (ledger F57).
  const model = useMemo(
    () =>
      rows.map((r) => ({
        key: r.node.id,
        level: r.level,
        parentKey: r.parent?.id,
        expanded: r.hasChildren ? r.expanded : undefined,
        cells: cellsOf(r),
      })),
    [rows],
  );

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

  // Virtualized above 50 rows by the kit (X-27): the tab stop's row stays rendered, and the
  // keyboard hook scrolls an off-window row in before focusing it.
  const view = useTreegridVirtualRows({ rows, rowKey: (r) => r.node.id, headerRows: 0 });

  const kb = useTreegridKeyboard({
    rows: model,
    onToggle,
    onKey,
    suspended: renaming !== null,
    scrollToRow: view.scrollToRow,
  });
  // An open rename's row stays rendered wherever the window is, so its input (the grid's one tab
  // stop then) and its typed text survive scrolling (ledger F47).
  view.pin(renaming?.id ?? kb.stop?.rowKey);

  // Focus requested by the page lands once its row is shown (after a refetch).
  const { setFocus } = kb;
  useEffect(() => {
    if (focusRequest && rows.some((r) => r.node.id === focusRequest.rowKey)) {
      setFocus(focusRequest, { dom: true });
      onFocused();
    }
  }, [focusRequest, rows, setFocus, onFocused]);

  return (
    <GridRegion ref={view.scrollRef}>
      <table
        role="treegrid"
        aria-label={t("categories.title")}
        aria-rowcount={view.ariaRowCount}
        className="w-full table-fixed border-collapse text-sm"
        style={ROW_RING_STYLE}
        {...kb.gridProps}
      >
        <colgroup>
          <col />
          <col className="w-9" />
          <col className="w-9" />
          <col className="w-9" />
        </colgroup>
        <tbody>
          {view.renderRows(
            (row, ariaRowIndex) => (
              <Row
                key={row.node.id}
                row={row}
                rowIndex={ariaRowIndex}
                {...props}
                renaming={renaming?.id === row.node.id ? renaming : null}
                editing={renaming !== null}
                kb={kb}
              />
            ),
            4,
          )}
        </tbody>
      </table>
    </GridRegion>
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
  // The row's hover surface and the kit's focus ring are drawn on its cells, as in ReportGrid:
  // a <tr> paints no rounded corners or ring of its own. An open menu takes the pointer, so the row
  // keeps its surface by the menu's state (DEC-1049).
  const surface = "p-0 align-middle group-hover/row:bg-accent group-has-[button[data-state=open]]/row:bg-accent";
  const ringEdge = { first: cn("rounded-l-md", rowRing("first")), middle: rowRing("middle"), last: cn("rounded-r-md", rowRing("last")) };
  const cellClass = "flex h-9 items-center justify-center";
  // The row's hover is already `accent`, the ghost button's own fill, so its icons use the page's (DEC-1048).
  const iconButton =
    "size-7 not-aria-disabled:hover:bg-background opacity-0 group-hover/row:opacity-100 group-focus-within/row:opacity-100 focus-visible:opacity-100";
  return (
    <tr
      role="row"
      {...CUT_ROW}
      {...kb.rowProps(id)}
      // While a rename is open its input is the grid's one tab stop (ledger F18).
      tabIndex={editing ? -1 : kb.rowProps(id).tabIndex}
      aria-rowindex={rowIndex}
      aria-level={level}
      aria-posinset={row.posinset}
      aria-setsize={row.setsize}
      aria-expanded={row.hasChildren ? row.expanded : undefined}
      className="group/row h-9 outline-none"
    >
      <td
        role="rowheader"
        {...kb.cellProps(id, 0)}
        tabIndex={renaming ? undefined : editing ? -1 : kb.cellProps(id, 0).tabIndex}
        className={cn(surface, ringEdge.first, "focus-visible:ring-focus-ring outline-none focus-visible:ring-[3px] focus-visible:ring-inset")}
      >
        <div className="relative flex h-9 min-w-0 items-center gap-1" style={{ paddingLeft: 12 + 16 * (level - 1) }}>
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
            onCommit={(value, via) => onRename(node, value, via)}
            onCancel={onCancelRename}
          />
        ) : (
          <span className={cn("flex min-w-0 items-center gap-1.5", archived && "text-muted-foreground")}>
            <CutText>{name}</CutText>
            {archived && (
              <>
                <ArchiveIcon aria-hidden className="size-3.5 shrink-0" />
                <span className="sr-only"> {t("categories.archived")}</span>
              </>
            )}
          </span>
        )}
        </div>
      </td>
      <td role="gridcell" className={cn(surface, ringEdge.middle)}>
        <div className={cellClass}>
        {!archived && (
          <Button
            variant="ghost"
            size="icon"
            className={iconButton}
            {...kb.cellProps(id, 1, { widgetKeys: BUTTON_KEYS })}
            tabIndex={editing ? -1 : kb.cellProps(id, 1).tabIndex}
            aria-label={t("categories.newSub", { name })}
            onClick={() => onAdd(node)}
          >
            <PlusIcon aria-hidden />
          </Button>
        )}
        </div>
      </td>
      <td role="gridcell" className={cn(surface, ringEdge.middle)}>
        <div className={cellClass}>
        {!archived && (
          <Button
            variant="ghost"
            size="icon"
            className={iconButton}
            {...kb.cellProps(id, 2, { widgetKeys: BUTTON_KEYS })}
            tabIndex={editing ? -1 : kb.cellProps(id, 2).tabIndex}
            aria-label={t("categories.rename", { name })}
            onClick={() => onStartRename(node)}
          >
            <PencilIcon aria-hidden />
          </Button>
        )}
        </div>
      </td>
      <td role="gridcell" className={cn(surface, ringEdge.last)}>
        <div className={cellClass}>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              className={cn(iconButton, "data-[state=open]:bg-background data-[state=open]:opacity-100")}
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
      </td>
    </tr>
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
  onCancel: (refocus: boolean) => void;
}) {
  const { t } = useTranslation();
  // Left as it opened, nothing is sent, also when the name changed meanwhile (DEC-760).
  const [opened] = useState(node.name);
  const [value, setValue] = useState(opened);
  const [edited, setEdited] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  const errorId = useId();
  const done = useRef(false);
  // The text last committed, and the one that last failed: committing a text that just failed
  // sends nothing, and leaving the input with it closes the rename like Esc (DEC-58).
  const committed = useRef<string | null>(null);
  const failed = useRef<string | null>(null);
  const commit = (via: "enter" | "blur") => {
    if (value === opened) return onCancel(via === "enter");
    committed.current = value;
    onCommit(value, via);
  };
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  // The popover closes when the text changes and returns with the next failed commit; the
  // input keeps focus on VALIDATION, also when a blur committed it (MASTER §7.2).
  const error = edited ? undefined : renaming.error;
  useEffect(() => {
    if (renaming.attempt === undefined) return;
    failed.current = committed.current;
    setEdited(false);
    ref.current?.focus();
  }, [renaming.attempt]);
  return (
    <div className="relative flex-1">
      <input
        ref={ref}
        value={value}
        aria-label={t("categories.rename", { name: node.name })}
        readOnly={renaming.pending}
        aria-busy={renaming.pending || undefined}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
        className="border-input focus-visible:ring-focus-ring aria-invalid:border-destructive h-8 w-full rounded-md border bg-transparent px-2 text-sm outline-none focus-visible:ring-[3px]"
        onChange={(e) => {
          setValue(e.target.value);
          setEdited(true);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            if (renaming.pending) return;
            if (value !== failed.current) commit("enter");
            else setEdited(false); // the failed text again: nothing is sent, the error shows again
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            if (renaming.pending) return; // the save can't be taken back (DEC-57)
            done.current = true;
            onCancel(true);
          }
        }}
        onBlur={(e) => {
          if (done.current || renaming.pending) return;
          if (value !== failed.current) return commit("blur");
          const leave = () => {
            done.current = true;
            onCancel(false);
          };
          // A click anywhere in the page leaves a failed rename (DEC-58); switching apps is not
          // leaving it (DEC-60). With no new focus target the engine may report the window's
          // focus loss before or after this blur, so decide once both are in (F19): an app
          // switch leaves the input the active element, or the document without focus.
          if (e.relatedTarget !== null) return leave();
          setTimeout(() => {
            const input = ref.current;
            if (done.current || !input?.isConnected) return;
            if (document.activeElement === input || !document.hasFocus()) return;
            leave();
          }, 0);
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
