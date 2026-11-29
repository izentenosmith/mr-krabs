import { useCallback, useRef, useState, type FocusEvent, type KeyboardEvent } from "react";

/**
 * STOPGAP (X-23): the treegrid keyboard model of pages/budget.md "Report grid (shared)" with
 * row and cell focus. U3's report kit owns the shared hook; this file is replaced by it
 * before U1's final review, and must not merge.
 *
 * Focusable elements carry `data-row` (the row id) and, for cells, `data-col` (0 = the row
 * header). A cell with no focusable element is empty and is skipped.
 */
export interface NavRow {
  id: string;
  level: number;
  parentId: string | null;
  hasChildren: boolean;
  expanded: boolean;
}

export interface Active {
  row: string;
  /** `null`: the row itself has focus. */
  col: number | null;
}

export interface TreegridNavOptions {
  rows: NavRow[];
  /** Number of cells per row (the column count never changes). */
  cols: number;
  onToggle: (id: string, expanded: boolean) => void;
  /** Page keys, tried first; return true when handled. */
  onKey?: (e: KeyboardEvent, at: Active) => boolean;
}

const esc = (s: string) => (typeof CSS !== "undefined" && CSS.escape ? CSS.escape(s) : s.replace(/"/g, '\\"'));

export function useTreegridNav({ rows, cols, onToggle, onKey }: TreegridNavOptions) {
  const gridRef = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState<Active | null>(null);
  const current = active && rows.some((r) => r.id === active.row) ? active : rows[0] ? { row: rows[0].id, col: null } : null;

  const element = useCallback((at: Active) => {
    const grid = gridRef.current;
    if (!grid) return null;
    const sel =
      at.col === null ? `[role="row"][data-row="${esc(at.row)}"]` : `[data-row="${esc(at.row)}"][data-col="${at.col}"]`;
    return grid.querySelector<HTMLElement>(sel);
  }, []);

  const focus = useCallback(
    (at: Active) => {
      const el = element(at);
      if (!el) return false;
      setActive(at);
      el.focus({ preventScroll: true });
      el.scrollIntoView?.({ block: "nearest" });
      return true;
    },
    [element],
  );

  const has = (row: string, col: number) => element({ row, col }) !== null;
  const cellsOf = (row: string) => Array.from({ length: cols }, (_, c) => c).filter((c) => has(row, c));

  const onKeyDownCapture = (e: KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (!gridRef.current?.contains(target)) return; // portaled menus and popovers
    if (target.closest("input, textarea")) return; // the inline rename keeps its keys
    const at = positionOf(target);
    if (!at) return;
    if (onKey?.(e, at)) return;
    const i = rows.findIndex((r) => r.id === at.row);
    const row = rows[i];
    if (!row) return;
    const handled = navigate(e, at, i, row);
    if (handled) {
      e.preventDefault();
      e.stopPropagation();
    }
  };

  const navigate = (e: KeyboardEvent, at: Active, i: number, row: NavRow): boolean => {
    const meta = e.metaKey;
    const ctrl = e.ctrlKey;
    const vertical = (step: number) => {
      for (let j = i + step; j >= 0 && j < rows.length; j += step) {
        const r = rows[j]!;
        if (at.col === null || has(r.id, at.col)) return focus({ row: r.id, col: at.col });
      }
      return true; // no such row: focus stays
    };
    const edgeRow = (last: boolean) => {
      const r = last ? rows.at(-1) : rows[0];
      return r ? focus({ row: r.id, col: at.col !== null && has(r.id, at.col) ? at.col : null }) : true;
    };
    const cells = cellsOf(row.id);
    switch (e.key) {
      case "ArrowDown":
        return meta ? edgeRow(true) : vertical(1);
      case "ArrowUp":
        return meta ? edgeRow(false) : vertical(-1);
      case "Home":
        return ctrl ? edgeRow(false) : cells[0] !== undefined && focus({ row: row.id, col: cells[0] });
      case "End":
        return ctrl ? edgeRow(true) : cells.at(-1) !== undefined && focus({ row: row.id, col: cells.at(-1)! });
      case "ArrowRight": {
        if (meta) return cells.at(-1) !== undefined && focus({ row: row.id, col: cells.at(-1)! });
        if (at.col === null) {
          if (row.hasChildren && !row.expanded) {
            onToggle(row.id, true);
            return true;
          }
          return cells[0] !== undefined && focus({ row: row.id, col: cells[0] });
        }
        const next = cells.find((c) => c > at.col!);
        return next === undefined ? true : focus({ row: row.id, col: next });
      }
      case "ArrowLeft": {
        if (meta) return cells[0] !== undefined && focus({ row: row.id, col: cells[0] });
        if (at.col === null) {
          if (row.hasChildren && row.expanded) {
            onToggle(row.id, false);
            return true;
          }
          return row.parentId ? focus({ row: row.parentId, col: null }) : true;
        }
        const prev = [...cells].reverse().find((c) => c < at.col!);
        return prev === undefined ? focus({ row: row.id, col: null }) : focus({ row: row.id, col: prev });
      }
      case "Enter":
        if (at.col === null && row.hasChildren) {
          onToggle(row.id, !row.expanded);
          return true;
        }
        return false;
      default:
        return false;
    }
  };

  /** Where an element sits: its row, and its cell unless it is the row itself. */
  const positionOf = (target: HTMLElement): Active | null => {
    const el = target.closest<HTMLElement>("[data-row]");
    if (!el || !gridRef.current?.contains(el)) return null;
    const col = el.dataset.col;
    return { row: el.dataset.row!, col: col === undefined ? null : Number(col) };
  };

  /** Tracks focus that arrives by click or programmatically. */
  const onFocus = (e: FocusEvent<HTMLDivElement>) => {
    const at = positionOf(e.target as HTMLElement);
    if (at) setActive(at);
  };

  const tabIndex = (row: string, col: number | null) =>
    current && current.row === row && current.col === col ? 0 : -1;

  return { gridRef, gridProps: { onKeyDownCapture, onFocus }, tabIndex, focus, active: current };
}
