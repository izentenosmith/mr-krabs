import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";

import { focusByKey } from "@/lib/focusByKey";

/**
 * One visible row of a treegrid, in order (budget.md "Keyboard", WAI-ARIA APG treegrid with
 * row and cell focus). Used by `ReportGrid` and the Categories tree (X-23).
 */
export interface TreegridRowModel {
  /** Stable id: survives refetches (category id, "section:expense", "header"). */
  key: string;
  /** The header row: cell focus only; it never takes row focus. */
  header?: boolean;
  level?: number;
  /** ← on a row that is not expanded moves here. */
  parentKey?: string;
  /** Present when the row can expand or collapse. */
  expanded?: boolean;
  /** Per column: whether that cell can take focus. Empty cells are `false` and are skipped. */
  cells: boolean[];
}

/** Where the roving focus is: a row (`col: null`) or one of its cells. */
export interface TreegridFocus {
  rowKey: string;
  col: number | null;
}

export type TreegridMove =
  | { type: "focus"; at: TreegridFocus }
  | { type: "toggle"; rowKey: string; expanded: boolean }
  | { type: "activate"; at: TreegridFocus }
  | { type: "none" };

const NONE: TreegridMove = { type: "none" };

const firstCell = (row: TreegridRowModel) => row.cells.indexOf(true);
const lastCell = (row: TreegridRowModel) => row.cells.lastIndexOf(true);
const isBody = (row: TreegridRowModel) => !row.header;

function cellAfter(row: TreegridRowModel, col: number, step: 1 | -1) {
  for (let c = col + step; c >= 0 && c < row.cells.length; c += step) if (row.cells[c]) return c;
  return -1;
}

/** Where a row lands when entered without a column: body rows take row focus. */
function entry(row: TreegridRowModel): TreegridFocus | null {
  if (isBody(row)) return { rowKey: row.key, col: null };
  const c = firstCell(row);
  return c < 0 ? null : { rowKey: row.key, col: c };
}

/** The nearest row from `index` in direction `step` that satisfies `ok`. */
function rowFrom(rows: TreegridRowModel[], index: number, step: 1 | -1, ok: (r: TreegridRowModel) => boolean) {
  for (let i = index + step; i >= 0 && i < rows.length; i += step) {
    const r = rows[i];
    if (r && ok(r)) return r;
  }
  return undefined;
}

const focusAt = (at: TreegridFocus | null): TreegridMove => (at ? { type: "focus", at } : NONE);

/**
 * The treegrid's key handling as a pure function: what a key does at `at`. Page keys are
 * handled before this (`onKey`).
 */
export function treegridMove(
  rows: TreegridRowModel[],
  at: TreegridFocus,
  e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">,
): TreegridMove {
  const index = rows.findIndex((r) => r.key === at.rowKey);
  const row = rows[index];
  if (!row || e.altKey || e.shiftKey) return NONE;
  const body = rows.filter(isBody);
  const jumpFirst = (e.ctrlKey && e.key === "Home") || (e.metaKey && e.key === "ArrowUp");
  const jumpLast = (e.ctrlKey && e.key === "End") || (e.metaKey && e.key === "ArrowDown");
  const rowStart = (!e.ctrlKey && e.key === "Home") || (e.metaKey && e.key === "ArrowLeft");
  const rowEnd = (!e.ctrlKey && e.key === "End") || (e.metaKey && e.key === "ArrowRight");

  if (jumpFirst || jumpLast) {
    const target = jumpFirst ? body[0] : body.at(-1);
    if (!target) return NONE;
    if (at.col === null || !target.cells[at.col]) return focusAt(entry(target));
    return focusAt({ rowKey: target.key, col: at.col });
  }
  if (rowStart || rowEnd) {
    const c = rowStart ? firstCell(row) : lastCell(row);
    return c < 0 ? NONE : focusAt({ rowKey: row.key, col: c });
  }

  if (at.col === null) {
    // Row focus.
    switch (e.key) {
      case "ArrowDown": {
        const next = rows[index + 1];
        return next ? focusAt(entry(next)) : NONE;
      }
      case "ArrowUp": {
        const prev = rows[index - 1];
        return prev ? focusAt(entry(prev)) : NONE;
      }
      case "ArrowRight":
        if (row.expanded === false) return { type: "toggle", rowKey: row.key, expanded: true };
        return firstCell(row) < 0 ? NONE : focusAt({ rowKey: row.key, col: firstCell(row) });
      case "ArrowLeft":
        if (row.expanded === true) return { type: "toggle", rowKey: row.key, expanded: false };
        return row.parentKey && rows.some((r) => r.key === row.parentKey)
          ? focusAt({ rowKey: row.parentKey, col: null })
          : NONE;
      case "Enter":
        return row.expanded === undefined ? NONE : { type: "toggle", rowKey: row.key, expanded: !row.expanded };
      default:
        return NONE;
    }
  }

  // Cell focus.
  const col = at.col;
  switch (e.key) {
    case "ArrowRight": {
      const c = cellAfter(row, col, 1);
      return c < 0 ? NONE : focusAt({ rowKey: row.key, col: c });
    }
    case "ArrowLeft": {
      if (col === 0) return isBody(row) ? focusAt({ rowKey: row.key, col: null }) : NONE;
      const c = cellAfter(row, col, -1);
      return c < 0 ? NONE : focusAt({ rowKey: row.key, col: c });
    }
    case "ArrowDown":
    case "ArrowUp": {
      const target = rowFrom(rows, index, e.key === "ArrowDown" ? 1 : -1, (r) => !!r.cells[col]);
      return target ? focusAt({ rowKey: target.key, col }) : NONE;
    }
    case "Enter":
      // The row header toggles; other cells are the page's (or follow their link).
      if (col === 0 && row.expanded !== undefined) {
        return { type: "toggle", rowKey: row.key, expanded: !row.expanded };
      }
      return { type: "activate", at };
    default:
      return NONE;
  }
}

/** Where focus goes when `rows` change under it (budget.md "After a refetch"). */
export function treegridRefocus(
  rows: TreegridRowModel[],
  at: TreegridFocus,
  oldIndex: number,
): TreegridFocus | null {
  const same = rows.find((r) => r.key === at.rowKey);
  const row = same ?? rows[Math.min(Math.max(oldIndex, 0), rows.length - 1)];
  if (!row) return null;
  if (at.col !== null && row.cells[at.col]) return { rowKey: row.key, col: at.col };
  return entry(row);
}

export interface UseTreegridKeyboardOptions {
  rows: TreegridRowModel[];
  onToggle: (rowKey: string, expanded: boolean) => void;
  /** Page keys, handled first; return true when handled. */
  onKey?: (e: KeyboardEvent, at: TreegridFocus) => boolean;
  /** Enter on a cell; return true when handled. Default: click the cell's first link or button. */
  onActivate?: (at: TreegridFocus) => boolean;
  /** Before a key moves focus; return true when the page moves it itself (a row not loaded yet). */
  onMove?: (to: TreegridFocus) => boolean;
  /** An edit is open: no keys are handled and focus is never moved. */
  suspended?: boolean;
  /** Virtualized grids: render row `index` so it can take focus. */
  scrollToRow?: (index: number) => void;
}

/** Keys a Radix DropdownMenu trigger handles itself (open on Enter, Space, ↓). */
export const MENU_TRIGGER_KEYS = ["Enter", " ", "ArrowDown"] as const;

/** Frames to wait for a virtualized row to render before giving up on focusing it. */
const MAX_FOCUS_FRAMES = 10;

/** A sticky cell is pinned on the sides whose offset is set. */
const isSet = (offset: string) => offset !== "" && offset !== "auto";

const elementKey = (rowKey: string, col: number | null) => `${rowKey}\u0000${col ?? "row"}`;

/**
 * Roving-tabindex keyboard for a treegrid: one tab stop, row and cell focus, empty cells
 * skipped (budget.md "Keyboard"). The page renders rows and cells and spreads the props.
 */
export function useTreegridKeyboard({
  rows,
  onToggle,
  onKey,
  onActivate,
  onMove,
  suspended = false,
  scrollToRow,
}: UseTreegridKeyboardOptions) {
  const [focus, setFocusState] = useState<TreegridFocus | null>(null);
  const elements = useRef(new Map<string, HTMLElement>());
  // What "focus was inside the grid" means (budget.md "After a refetch"; F43, F53, F54): the
  // last element in the page to take focus was a row or cell, or an element inside one (a
  // cell's button, a widget). Tracked at the document, so a round trip through a portal menu
  // and back to a cell's button counts. Focus moving to the body while its element stays in
  // the page (a click on blank page area) is a departure; a window blur (an app switch) is
  // not, because the element stays the active element.
  const lastFocused = useRef<HTMLElement | null>(null);
  // Focus is on its way to a row still being scrolled in; whatever takes focus first ends it.
  const isLanding = useRef(false);
  useEffect(() => {
    /** The row or cell that holds `el` (a cell wins over its row), as a focus position. */
    const ownerOf = (el: EventTarget | null): TreegridFocus | null => {
      if (!(el instanceof Node)) return null;
      let owner: TreegridFocus | null = null;
      for (const [key, g] of elements.current) {
        if (g !== el && !g.contains(el)) continue;
        const [rowKey = "", col = "row"] = key.split("\u0000");
        const at = { rowKey, col: col === "row" ? null : Number(col) };
        if (!owner || owner.col === null) owner = at;
      }
      return owner;
    };
    const onFocusIn = (e: FocusEvent) => {
      isLanding.current = false;
      const owner = ownerOf(e.target);
      lastFocused.current = owner ? (e.target as HTMLElement) : null;
      // Focus that lands inside a cell some other way (a click on its button, a menu handing
      // focus back) moves the roving stop there too, so the restore and the pinned row follow
      // where the user is (DEC-44 F1, F2).
      const now = latest.current.focus;
      if (owner && (!now || now.rowKey !== owner.rowKey || now.col !== owner.col)) {
        setFocusState(owner);
        lastIndex.current = latest.current.rows.findIndex((r) => r.key === owner.rowKey);
      }
    };
    const onFocusOut = (e: FocusEvent) => {
      if (e.relatedTarget !== null) return; // a focusin follows and decides
      const left = e.target;
      queueMicrotask(() => {
        const onBody = document.activeElement === null || document.activeElement === document.body;
        const stillHere = left instanceof Node && left.isConnected;
        if (onBody && stillHere && lastFocused.current === left) {
          lastFocused.current = null;
        }
      });
    };
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    return () => {
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
    };
  }, []);
  const lastIndex = useRef(-1);
  const latest = useRef({ rows, suspended, scrollToRow, focus });
  latest.current = { rows, suspended, scrollToRow, focus };

  // The roving stop: the focused position, or the first body row (else the first header cell).
  const firstBody = rows.find(isBody) ?? rows[0];
  const stop =
    focus && rows.some((r) => r.key === focus.rowKey) ? focus : firstBody ? entry(firstBody) : null;

  const focusDom = useCallback((at: TreegridFocus, byKey = false, attempt = 0) => {
    const focusEl = byKey ? focusByKey : (e: HTMLElement, o: FocusOptions) => e.focus(o);
    const el = elements.current.get(elementKey(at.rowKey, at.col));
    if (!el) {
      const index = latest.current.rows.findIndex((r) => r.key === at.rowKey);
      // Not rendered (virtualized): scroll it in, then try again for a few frames while the
      // virtualizer re-renders. Stop if focus has moved on meanwhile.
      isLanding.current = index >= 0 && !!latest.current.scrollToRow && attempt < MAX_FOCUS_FRAMES;
      if (!isLanding.current) return;
      if (attempt === 0) latest.current.scrollToRow?.(index);
      requestAnimationFrame(() => {
        const now = latest.current.focus;
        if (now && now.rowKey === at.rowKey && now.col === at.col) focusDom(at, byKey, attempt + 1);
      });
      return;
    }
    if (at.col === null) {
      // A row scrolls only on the block axis: the horizontal position never jumps.
      const scroller = el.closest<HTMLElement>("[data-treegrid-scroll]");
      const left = scroller?.scrollLeft;
      focusEl(el, { preventScroll: true });
      el.scrollIntoView?.({ block: "nearest" });
      if (scroller && left !== undefined) scroller.scrollLeft = left;
    } else {
      // WebKit's own scroll on focus ignores the region's scroll padding and can leave the cell out of
      // sight. A pinned cell is always in view: the grid doesn't move on the axis that pins it.
      const cell = el.closest<HTMLElement>("td, th") ?? el;
      const scroller = cell.closest<HTMLElement>("[data-treegrid-scroll]");
      const [left, top] = [scroller?.scrollLeft, scroller?.scrollTop];
      focusEl(el, { preventScroll: true });
      cell.scrollIntoView?.({ block: "nearest", inline: "nearest" });
      if (!scroller || left === undefined || top === undefined) return;
      const pin = getComputedStyle(cell);
      if (pin.position !== "sticky") return;
      if (isSet(pin.left) || isSet(pin.right)) scroller.scrollLeft = left;
      if (isSet(pin.top) || isSet(pin.bottom)) scroller.scrollTop = top;
    }
  }, []);

  const setFocus = useCallback(
    (at: TreegridFocus, opts?: { dom?: boolean; /** A key moved it. */ byKey?: boolean }) => {
      setFocusState(at);
      lastIndex.current = latest.current.rows.findIndex((r) => r.key === at.rowKey);
      if (opts?.dom) focusDom(at, opts.byKey);
    },
    [focusDom],
  );

  // After the rows change (refetch, collapse), keep focus on the same row, else the nearest.
  useLayoutEffect(() => {
    const { focus, suspended } = latest.current;
    if (suspended) {
      // An open edit owns focus: when these rows take its element away, focus is lost with the
      // edit, not "inside the grid", so a later refetch must not bring it back (X-31).
      if (lastFocused.current && !lastFocused.current.isConnected) lastFocused.current = null;
      return;
    }
    if (!focus) return;
    const next = treegridRefocus(rows, focus, lastIndex.current);
    if (!next) return;
    const moved = next.rowKey !== focus.rowKey || next.col !== focus.col;
    if (moved) setFocusState(next);
    lastIndex.current = rows.findIndex((r) => r.key === next.rowKey);
    const active = document.activeElement;
    const lost =
      !!lastFocused.current &&
      !lastFocused.current.isConnected &&
      (active === null || active === document.body);
    // The row it was going to is gone (X-575): the wait for it is over, so go to the one in its place.
    if (lost || (moved && isLanding.current)) focusDom(next);
  }, [rows, focusDom]);

  const onKeyDown = (at: TreegridFocus, widgetKeys?: readonly string[]) => (e: KeyboardEvent) => {
    if (latest.current.suspended) return;
    // A row handles only keys pressed on the row itself: a key from one of its cells (one the
    // cell left alone, or one it passed to its widget) must not bubble into a row move (X-25).
    if (at.col === null && e.target !== e.currentTarget) return;
    // A one-widget cell's own keys (a menu trigger's Enter, Space, ↓) belong to the widget.
    if (widgetKeys?.includes(e.key) && !e.metaKey && !e.ctrlKey) return;
    // Keys typed in a control inside a cell belong to that control.
    if (e.target !== e.currentTarget && isTextControl(e.target)) return;
    if (onKey?.(e, at)) {
      e.preventDefault();
      return;
    }
    const move = treegridMove(latest.current.rows, at, e);
    if (move.type === "none") {
      // No cell further on: the browser's own scroll would take the focused one out of view. WebKit's is
      // smooth, and still running at the next key it undoes that move's scroll (Design/DEC-1070, FF-11).
      if (at.col !== null && /^Arrow/.test(e.key) && !e.altKey && !e.shiftKey) e.preventDefault();
      return;
    }
    // ⌘/Ctrl+Enter is not an activation and toggles nothing: neither the page's action, the
    // default nor a widget's own (a menu trigger, a link) runs. It is not stopped, so outer
    // shortcuts still see it (F44, F55, F56).
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (move.type === "toggle") onToggle(move.rowKey, move.expanded);
    else if (move.type === "focus") {
      if (!onMove?.(move.at)) setFocus(move.at, { dom: true, byKey: true });
    } else if (!onActivate?.(move.at)) {
      const el = elements.current.get(elementKey(move.at.rowKey, move.at.col));
      // An aria-disabled link or button is never pressed (F35, F45).
      el?.querySelector<HTMLElement>(
        'a[href]:not([aria-disabled="true"]), button:not([disabled]):not([aria-disabled="true"])',
      )?.click();
    }
  };

  const register = (key: string) => (el: HTMLElement | null) => {
    if (el) elements.current.set(key, el);
    else elements.current.delete(key);
  };

  const common = (at: TreegridFocus, widgetKeys?: readonly string[]) => {
    const isStop = !!stop && stop.rowKey === at.rowKey && stop.col === at.col;
    return {
      tabIndex: isStop ? 0 : -1,
      ref: register(elementKey(at.rowKey, at.col)),
      onKeyDown: onKeyDown(at, widgetKeys),
      onFocus: (e: React.FocusEvent) => {
        if (e.target !== e.currentTarget) return;
        if (!focus || focus.rowKey !== at.rowKey || focus.col !== at.col) setFocus(at);
      },
    };
  };

  return {
    focus,
    setFocus,
    /** The roving tab stop (virtualized grids keep its row rendered). */
    stop,
    /** Spread on the element with `role="treegrid"` (kept for the interface; no handlers now). */
    gridProps: {},
    rowProps: (rowKey: string) => ({ ...common({ rowKey, col: null }), "data-treegrid-row": rowKey }),
    /**
     * Spread on the gridcell, or on a cell's single interactive widget (WAI-ARIA grid: a
     * one-widget cell focuses its widget). `widgetKeys` are left to that widget.
     */
    cellProps: (rowKey: string, col: number, options?: { widgetKeys?: readonly string[] }) =>
      common({ rowKey, col }, options?.widgetKeys),
  };
}

function isTextControl(target: EventTarget) {
  return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement;
}
