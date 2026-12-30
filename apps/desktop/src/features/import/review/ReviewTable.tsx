import { useEffect, useId, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type Ref } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ArrowLeftRight, CircleAlert, HandCoins, MoreHorizontal, Users } from "lucide-react";
import type { ImportRowDto } from "@mr-krabs/api-client";

import { CUT_ROW, CutText } from "@/components/CutText";
import { isNegative, isZero } from "@/components/report/ReportAmount";
import { GridRegion } from "@/components/treegrid/GridRegion";
import { ROW_RING_STYLE, rowRing } from "@/components/treegrid/rowRing";
import { MENU_TRIGGER_KEYS, useTreegridKeyboard, type TreegridFocus, type TreegridRowModel } from "@/components/treegrid/useTreegridKeyboard";
import { useTreegridVirtualRows } from "@/components/treegrid/useTreegridVirtualRows";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";

import type { Lock } from "../ImportProvider";
import { firstHere } from "./firstHere";
import { countSelected, isSelected, type Selection } from "./selection";
import { isQuiet, type RowWords } from "./words";

const ROW_HEIGHT = 52;
/** Five rows and the header (pages/importar.md "Scrolling"). */
const MIN_HEIGHT = 296;
const HEADER = "header";

/** Columns that take focus. */
const CHECK = 0;
const CATEGORY = 3;
const MENU = 6;
const focusable = (...cols: number[]) => Array.from({ length: MENU + 1 }, (_, i) => cols.includes(i));
const HEADER_CELLS = focusable(CHECK);
/** Keys a link handles itself. */
const LINK_KEYS = ["Enter"] as const;
/** One not loaded has them all, so a key can go to it. */
const WAITING_CELLS = focusable(CHECK, MENU);

/** What the columns that never change take: checkbox, date, a description of 9rem and the menu. */
const FIXED = 32 + 64 + 144 + 36;
const AMOUNT_PADDING = 16;

/** Where focus has to go: to the first of these rows there is, or to a place in the list, once loaded. */
export type Target = { ids: readonly string[]; isAwaited?: boolean } | { index: number; col: number | null };

export interface ReviewTableHandle {
  focus: (target: Target) => void;
  /** The row that last had focus, else the first. */
  focusLast: () => void;
}

interface Slot {
  key: string;
  /** Not loaded yet. */
  row?: ImportRowDto;
}

/** What the row's menu does. */
export type RowAction = "share" | "turn" | "rule" | "ignore" | "omit" | "restore";

interface Props {
  rows: ImportRowDto[];
  /** How many more there are, still on their way. */
  missing: number;
  /** Asks for the rows up to this place. */
  need: (index: number) => void;
  isBusy: boolean;
  /** Nothing can be changed now. */
  lock: Lock;
  words: RowWords;
  selection: Selection;
  onSelect: (id: string) => void;
  onSelectAll: (isAll: boolean) => void;
  onOpen: (row: ImportRowDto) => void;
  onAct: (row: ImportRowDto, action: RowAction) => void;
  ref: Ref<ReviewTableHandle>;
}

/** The rows of one filter (pages/importar.md "Rows"). Mounted again for another one, so it starts at the top. */
export function ReviewTable({ rows, missing, need, isBusy, words, selection, onSelectAll, ref, ...actions }: Props) {
  const { t } = useTranslation();
  const slots = useMemo<Slot[]>(
    () => [...rows.map((row) => ({ key: row.id, row })), ...Array.from({ length: missing }, (_, i) => ({ key: `wait-${rows.length + i}` }))],
    [rows, missing],
  );
  const model = useMemo<TreegridRowModel[]>(
    () => [
      { key: HEADER, header: true, cells: HEADER_CELLS },
      ...slots.map(({ key, row }) => ({ key, level: 1, cells: row ? focusable(CHECK, linksToRule(row, words) ? CATEGORY : CHECK, hasMenu(row) ? MENU : CHECK) : WAITING_CELLS })),
    ],
    // `words` only names what `rows` say.
    [slots], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const view = useTreegridVirtualRows({ rows: slots, rowKey: (s) => s.key, rowHeight: ROW_HEIGHT, minHeight: MIN_HEIGHT });

  /** The last place asked for; `from` had focus then, so a user who moved on isn't pulled back. */
  const [target, setTarget] = useState<{ to: Target; from: Element | null } | null>(null);
  const aim = (to: Target) => setTarget({ to, from: document.activeElement });

  const go = (index: number, col: number | null) => {
    const at = Math.min(Math.max(index, 0), slots.length - 1);
    if (at < rows.length) kb.setFocus({ rowKey: rows[at]!.id, col: colIn(rows[at]!, col) }, { dom: true });
    else aim({ index: at, col });
  };
  const onKey = (e: KeyboardEvent, at: TreegridFocus) => {
    if (e.key !== "Meta" && e.key !== "Shift") setTarget(null); // the last key wins
    if (e.metaKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "a") {
      onSelectAll(true);
      return true;
    }
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false;
    const index = rows.findIndex((r) => r.id === at.rowKey);
    if (index < 0) return false;
    if (e.key === "PageDown" || e.key === "PageUp") {
      const height = Math.max(view.scrollRef.current?.clientHeight ?? 0, MIN_HEIGHT);
      const page = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
      go(index + (e.key === "PageDown" ? page : -page), at.col === CATEGORY ? null : at.col);
      return true;
    }
    if (at.col !== null) return false;
    if (e.key === "Enter") actions.onOpen(rows[index]!);
    else if (e.key === " ") actions.onSelect(at.rowKey);
    else return false;
    return true;
  };
  const kb = useTreegridKeyboard({
    rows: model,
    onToggle: () => {},
    onKey,
    onMove: (to) => {
      const index = slots.findIndex((s) => s.key === to.rowKey);
      if (index < rows.length) return false;
      go(index, to.col);
      return true;
    },
    // The model's first row is the header.
    scrollToRow: (index) => view.scrollToRow(index - 1),
  });
  const stop = kb.stop?.rowKey === HEADER ? rows[0]?.id : kb.stop?.rowKey;
  view.pin(stop);

  const { setFocus } = kb;
  useEffect(() => {
    if (!target) return;
    const { to, from } = target;
    const active = document.activeElement;
    if (active && active !== from && active !== document.body && from?.isConnected) return setTarget(null);
    const found = "index" in to ? rows[to.index] : firstHere(to.ids, rows);
    if (found) {
      setTarget(null);
      setFocus({ rowKey: found.id, col: "index" in to ? colIn(found, to.col) : null }, { dom: true });
    } else if (missing === 0 || !("index" in to || to.isAwaited)) setTarget(null);
  }, [target, rows, missing, setFocus]);

  // What is on screen, or where focus is going, asks for its rows.
  const isAwaiting = target !== null && ("index" in target.to || !!target.to.isAwaited);
  const wanted = Math.max(view.lastShown(), !isAwaiting ? 0 : "index" in target!.to ? target!.to.index : rows.length);
  useEffect(() => {
    if (missing > 0) need(wanted);
  });

  useImperativeHandle(ref, () => ({
    focus: aim,
    focusLast: () => {
      if (stop !== undefined) setFocus({ rowKey: stop, col: null }, { dom: true });
    },
  }));

  const widths = useWidths(view.scrollRef);
  const total = slots.length;
  const picked = countSelected(selection, total, rows);
  return (
    <GridRegion ref={view.scrollRef} className="rounded-lg border" style={view.scrollPadding}>
      <table
        role="treegrid"
        aria-label={t("import.reviewTitle")}
        aria-rowcount={view.ariaRowCount}
        aria-multiselectable
        aria-busy={isBusy || isAwaiting || undefined}
        className="w-full table-fixed border-separate border-spacing-0 text-sm"
        style={ROW_RING_STYLE}
        {...kb.gridProps}
      >
        <colgroup>
          <col style={{ width: 32 }} />
          <col style={{ width: 64 }} />
          <col />
          <col style={{ width: widths.category }} />
          <col style={{ width: widths.decision }} />
          <col style={{ width: widths.amount }} />
          <col style={{ width: 36 }} />
        </colgroup>
        <thead>
          <tr role="row" aria-rowindex={1} className="h-9">
            <th role="columnheader" className={cn(HEAD, "px-2")}>
              <Checkbox
                {...kb.cellProps(HEADER, CHECK, { widgetKeys: [" "] })}
                aria-label={t("import.review.selectAll")}
                checked={total > 0 && picked === total}
                isMixed={picked > 0 && picked < total}
                onChange={() => onSelectAll(picked !== total)}
              />
            </th>
            {COLUMNS.map((col) => (
              <th key={col} role="columnheader" scope="col" className={cn(HEAD, "px-2", col === "amount" ? "text-right" : "text-left")}>
                {t(`import.review.col.${col}`)}
              </th>
            ))}
            <td role="gridcell" className={HEAD} />
          </tr>
        </thead>
        <tbody>
          {view.renderRows(
            ({ key, row }, index) =>
              row ? (
                <ReviewRow key={key} row={row} index={index} words={words} kb={kb} isChecked={isSelected(selection, row.id)} {...actions} />
              ) : (
                <tr key={key} role="row" aria-rowindex={index} aria-level={1} className="text-muted-foreground">
                  <td role="gridcell" colSpan={2} className="border-b" />
                  <td role="gridcell" colSpan={5} className="border-b px-2" style={{ height: ROW_HEIGHT }}>
                    {t("shell.loading")}
                  </td>
                </tr>
              ),
            7,
          )}
        </tbody>
      </table>
    </GridRegion>
  );
}

const COLUMNS = ["date", "description", "category", "decision", "amount"] as const;
const HEAD = "bg-background text-muted-foreground sticky top-0 z-10 h-9 border-b p-0 text-xs font-medium";

const linksToRule = (row: ImportRowDto, words: RowWords) => {
  const category = words.category(row);
  return category !== null && category !== "missing" && category.source === "rule" && row.ruleId !== null;
};

/** A line of $0 has nothing to offer (DEC-553). */
const hasMenu = (row: ImportRowDto) => row.decision !== "skip" || row.canRestore;

/** The menu's items and their texts, in order (pages/importar.md "The row menu"). */
function actionsOf(row: ImportRowDto) {
  const items: [RowAction, "share" | "toCredit" | "toCharge" | "createRule" | "ignoreSuggestion" | "restore" | "skip"][] = [["share", "share"]];
  if (row.amount && !isZero(row.amount)) items.push(["turn", isNegative(row.amount) ? "toCredit" : "toCharge"]);
  items.push(["rule", "createRule"]);
  if (row.categorySource === "suggested") items.push(["ignore", "ignoreSuggestion"]);
  items.push(row.decision === "skip" ? ["restore", "restore"] : ["omit", "skip"]);
  return items;
}

/** A place in a row, or the row itself when it has nothing there. */
const colIn = (row: ImportRowDto, col: number | null) => (col === MENU && !hasMenu(row) ? null : col);

/** The amount is never cut: when it grows, Qué se hará gives way and then Categoría, down to 6rem. */
function useWidths(region: { current: HTMLDivElement | null }) {
  const [amount, setAmount] = useState(104);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const el = region.current;
    if (!el) return;
    const measure = () => setRoom(el.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [region]);
  // After every render: scrolling brings amounts not measured yet. It ends, as the width only grows to the widest drawn.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    const widths = [...(region.current?.querySelectorAll<HTMLElement>("[data-amount-content]") ?? [])].map(
      (el) => Math.ceil(el.getBoundingClientRect().width) + AMOUNT_PADDING,
    );
    const widest = Math.max(0, ...widths);
    if (widest > amount) setAmount(widest);
  });
  const left = room === 0 ? 152 + 176 : room - FIXED - amount;
  const decision = Math.min(176, Math.max(96, left - 152));
  return { amount, decision, category: Math.min(152, Math.max(96, left - decision)) };
}

function Checkbox({ isMixed = false, ref, ...props }: Omit<React.ComponentProps<"input">, "type"> & { isMixed?: boolean; ref?: React.RefCallback<HTMLElement> }) {
  const own = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (own.current) own.current.indeterminate = isMixed;
  }, [isMixed]);
  return (
    <input
      type="checkbox"
      {...props}
      ref={(el) => {
        own.current = el;
        ref?.(el);
      }}
      className="accent-primary block size-4"
    />
  );
}

function ReviewRow({
  row,
  index,
  words,
  kb,
  isChecked,
  lock,
  onSelect,
  onOpen,
  onAct,
}: {
  row: ImportRowDto;
  index: number;
  words: RowWords;
  kb: ReturnType<typeof useTreegridKeyboard>;
  isChecked: boolean;
} & Pick<Props, "lock" | "onSelect" | "onOpen" | "onAct">) {
  const { t } = useTranslation();
  const name = row.fileDescription;
  const reasonId = useId();
  /** Its menu closes because of a choice, not Escape. */
  const hasActed = useRef(false);
  const decision = words.decision(row);
  const category = words.category(row);
  const notes = words.notes(row);
  // As Transacciones draws them (transactions.md, DEC-242).
  const TransferIcon = row.transfer === "between_people" ? HandCoins : row.transfer && ArrowLeftRight;
  // Only an income category makes money in income; without one yet it says nothing (design/DEC-1002).
  const isIncome = row.amount !== null && !isNegative(row.amount) && row.categoryId !== null && !row.isRefund;
  const tone = isQuiet(row) ? "text-muted-foreground" : "";
  const cell = (edge: "first" | "middle" | "last") => cn("h-[52px] border-b p-0 px-2 align-middle group-hover/row:bg-accent/50", rowRing(edge));
  const under = "text-muted-foreground flex min-w-0 items-center gap-1 text-xs";
  const open = (e: MouseEvent) => {
    const el = e.target as Element;
    // The menu's own presses come through React from outside the row.
    if (!e.currentTarget.contains(el) || el.closest("a, button, [data-check]")) return;
    onOpen(row);
  };
  return (
    <tr
      role="row"
      {...CUT_ROW}
      {...kb.rowProps(row.id)}
      aria-rowindex={index}
      aria-level={1}
      aria-selected={isChecked}
      onClick={open}
      className={cn("group/row cursor-pointer outline-none", tone)}
    >
      <td role="gridcell" data-check="" className={cn(cell("first"), "cursor-default")}>
        <Checkbox
          {...kb.cellProps(row.id, CHECK, { widgetKeys: [" "] })}
          aria-label={t("import.review.selectRow", { name })}
          checked={isChecked}
          onChange={() => onSelect(row.id)}
        />
      </td>
      <td role="gridcell" className={cn(cell("middle"), "whitespace-nowrap tabular-nums")}>
        {words.date(row)}
      </td>
      <td role="rowheader" className={cell("middle")}>
        <div className="flex min-w-0">
          <CutText label={t("import.review.col.description")}>{name}</CutText>
        </div>
        {(row.split || notes) && (
          <div className={under}>
            {row.split && (
              <>
                <Users aria-hidden className="size-3 shrink-0" />
                <span className="shrink-0">{t("import.review.shared")}</span>
                {notes && <span aria-hidden>·</span>}
              </>
            )}
            {notes && <CutText>{notes}</CutText>}
          </div>
        )}
      </td>
      <td role="gridcell" className={cell("middle")}>
        {category === null ? (
          "—"
        ) : category === "missing" ? (
          <span className="text-warning flex items-center gap-1">
            <CircleAlert aria-hidden className="size-4 shrink-0" />
            {t("import.review.noCategory")}
          </span>
        ) : (
          <>
            <div className="flex min-w-0">
              <CutText label={t("import.review.col.category")}>{category.name}</CutText>
            </div>
            {category.source && (
              <div className={under}>
                {category.source === "rule" && row.ruleId ? (
                  <Link
                    to="/rules"
                    search={{ rule: row.ruleId }}
                    {...kb.cellProps(row.id, CATEGORY, { widgetKeys: LINK_KEYS })}
                    aria-label={t("import.review.ruleOf", { name })}
                    className="focus-visible:ring-focus-ring rounded-sm underline outline-none focus-visible:ring-[3px]"
                  >
                    {t("import.review.source.rule")}
                  </Link>
                ) : (
                  t(`import.review.source.${category.source}`)
                )}
              </div>
            )}
          </>
        )}
      </td>
      <td role="gridcell" className={cell("middle")}>
        <div className={cn("flex min-w-0 items-center gap-1", decision.is === "pending" && "text-warning", decision.is === "error" && "text-destructive")}>
          {decision.is !== "decided" && <CircleAlert aria-hidden className="size-4 shrink-0" />}
          <CutText label={t("import.review.col.decision")}>{decision.text}</CutText>
        </div>
        {decision.under && (
          <div className={under}>
            <CutText>{decision.under}</CutText>
          </div>
        )}
      </td>
      <td role="gridcell" className={cn(cell("middle"), "text-right whitespace-nowrap")}>
        <span
          data-amount-content=""
          className={cn(
            "inline-flex items-center gap-1 tabular-nums",
            TransferIcon ? "text-muted-foreground" : isIncome && tone === "" && "text-success",
          )}
        >
          {row.amount?.display ?? "—"}
          {TransferIcon && <TransferIcon aria-hidden className="size-3.5" />}
        </span>
      </td>
      <td role="gridcell" className={cn(cell("last"), "px-0.5")}>
        {hasMenu(row) && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" className="size-8" {...kb.cellProps(row.id, MENU, { widgetKeys: MENU_TRIGGER_KEYS })} aria-label={t("import.more", { name })}>
                <MoreHorizontal aria-hidden />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent
              align="end"
              onCloseAutoFocus={(e) => {
                if (!hasActed.current) return;
                hasActed.current = false;
                e.preventDefault(); // to the row, whose menu now offers the opposite
                kb.setFocus({ rowKey: row.id, col: null }, { dom: true });
              }}
            >
              {actionsOf(row).map(([action, label]) => {
                const cantShare = action === "share" && !row.canShare;
                return (
                  <DropdownMenuItem
                    key={action}
                    aria-disabled={lock.locked || cantShare || undefined}
                    aria-describedby={[lock["aria-describedby"], cantShare && reasonId].filter(Boolean).join(" ") || undefined}
                    className="aria-disabled:opacity-50"
                    onSelect={(e) => {
                      if (lock.locked || cantShare) return e.preventDefault();
                      hasActed.current = true;
                      onAct(row, action);
                    }}
                  >
                    <span className="min-w-0">
                      {t(`import.review.${label}`)}
                      {cantShare && (
                        <span id={reasonId} aria-hidden className="block max-w-56 text-xs">
                          {t("import.review.cantShare")}
                        </span>
                      )}
                    </span>
                  </DropdownMenuItem>
                );
              })}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </td>
    </tr>
  );
}
