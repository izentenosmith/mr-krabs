import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/** Marks the row a `CutText` belongs to: its hover and focus drive the tooltip. */
export const CUT_ROW = { "data-cut-row": "" } as const;

/**
 * Marks a grid cell: its explanation opens only while focus is in that cell, above its own word,
 * because a grid's row can be wider than the window (Design/DEC-1052).
 */
export const CUT_CELL = { "data-cut-cell": "" } as const;
const cellOf = (el: Element) => el.closest("[data-cut-cell]");

// Whether the last input was a pointer press: focus that follows one (a click, a dialog closed by
// a click handing focus back to its row) is not keyboard focus, so it opens no tooltips (DEC-256).
let pointerLast = false;
if (typeof document !== "undefined") {
  document.addEventListener("pointerdown", () => (pointerLast = true), true);
  document.addEventListener("mousedown", () => (pointerLast = true), true);
  document.addEventListener("keydown", () => (pointerLast = false), true);
}

/**
 * The row's cut names, in order, then its explanations, each said once (Design/DEC-1018). One name
 * alone holds the list: the focused grid cell's explained word, else the first name in the list.
 */
function cutList(row: HTMLElement, el: HTMLElement): Pick<Hint, "list" | "listed"> {
  const names = [...row.querySelectorAll<HTMLElement>("[data-cut-text]")];
  const cuts = names.filter(isCut);
  const explained = names.filter(
    (n) => n.dataset.cutExplanation && (cellOf(n)?.contains(document.activeElement) ?? true),
  );
  const holder = explained.find(cellOf) ?? cuts[0] ?? explained[0];
  if (holder !== el) return { list: null, listed: !!holder };
  const list = [
    ...cuts.map((c) => ({ label: c.dataset.cutLabel ?? null, text: c.textContent ?? "" })),
    ...[...new Set(explained.map((n) => n.dataset.cutExplanation ?? ""))].map((text) => ({ label: null, text })),
  ];
  return { list, listed: true };
}

type Item = { label: string | null; text: string };
/**
 * `list`: on keyboard focus, the row's cut names, held by one of them alone (DEC-259).
 * `listed`: some name in the row holds a list.
 */
type Hint = { hover: boolean; focus: boolean; cut: boolean; list: Item[] | null; listed: boolean };
const NO_LIST = { list: null, listed: false };
const same = (a: Hint, b: Hint) =>
  a.hover === b.hover && a.focus === b.focus && a.cut === b.cut && a.listed === b.listed && JSON.stringify(a.list) === JSON.stringify(b.list);
const isCut = (el: Element) =>
  el.scrollWidth > el.clientWidth || (el.hasAttribute("data-cut-lines") && el.scrollHeight > el.clientHeight);

/**
 * A name that truncates with "…" and, when cut, shows its full text in a tooltip (MASTER §5.1,
 * DEC-247) above it, or below it when it takes two `lines`:
 * - the pointer shows only the tooltip of the name under it; in a row with a single name, anywhere
 *   on the row counts (DEC-256);
 * - keyboard focus anywhere in its row shows one tooltip above the first cut name, listing every
 *   cut name in the row, each labelled by its column (`label`) when it has one; a single cut name
 *   shows alone (DEC-259); in a `CUT_CELL`, an explanation joins only while its cell holds focus,
 *   and the tooltip is then above that word (Design/DEC-1052); focus in a form field of the row
 *   (input, select) shows none (DEC-275);
 * - Escape closes it, wherever focus is.
 * Its row is the nearest ancestor spread with `CUT_ROW`.
 */
export function CutText({
  children,
  label,
  lines: maxLines,
  explanation,
  className,
  ...rest
}: {
  /** Text, or text with an icon in it (`lines`). */
  children: ReactNode;
  /** The column's header ("Categoría"), for the keyboard-focus list of a row's cut names. */
  label?: string;
  /** Wraps to two lines before it truncates (pages/reglas.md). */
  lines?: 2;
  /** An explanatory hint (MASTER §5.1): shows whether or not the name is cut, after it. */
  explanation?: string;
} & Omit<ComponentProps<"span">, "children">) {
  const ref = useRef<HTMLSpanElement>(null);
  const [hint, setHintState] = useState<Hint>({ hover: false, focus: false, cut: false, ...NO_LIST });
  // A pointer crossing inside a row re-runs every name's handler: only a change re-renders.
  const setHint = (next: (h: Hint) => Hint) =>
    setHintState((h) => {
      const n = next(h);
      return same(h, n) ? h : n;
    });

  useEffect(() => {
    const el = ref.current;
    const row = el?.closest<HTMLElement>("[data-cut-row]");
    if (!el || !row) return;
    const cut = () => isCut(el);
    const alone = () => row.querySelectorAll("[data-cut-text]").length === 1;
    const over = (e: Event) =>
      setHint((h) => ({ ...h, hover: alone() || el.contains(e.target as Node), cut: cut() }));
    // The row's own mouseenter follows the mouseover of the name under the pointer: in a row with
    // several names it must not undo that hover (N-209).
    const enter = () => {
      if (alone()) setHint((h) => ({ ...h, hover: true, cut: cut() }));
    };
    const leave = () => setHint((h) => ({ ...h, hover: false }));
    const focusIn = (e: FocusEvent) => {
      // A form field holds the user's typing: it opens no row tooltip, and closes one, whether
      // reached by keyboard or by a click (DEC-275).
      if ((e.target as Element).matches("input, select, textarea"))
        setHint((h) => ({ ...h, focus: false, ...NO_LIST }));
      else if (!pointerLast) setHint((h) => ({ ...h, focus: true, cut: cut(), ...cutList(row, el) }));
      // A click moved focus inside a grid's row: the explanation of the cell it left goes.
      else if (row.querySelector("[data-cut-cell]")) setHint((h) => ({ ...h, focus: false, ...NO_LIST }));
    };
    const focusOut = (e: FocusEvent) => {
      if (!row.contains(e.relatedTarget as Node | null)) setHint((h) => ({ ...h, focus: false, ...NO_LIST }));
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setHint((h) => ({ ...h, hover: false, focus: false, ...NO_LIST }));
    };
    row.addEventListener("mouseover", over);
    row.addEventListener("mouseenter", enter);
    row.addEventListener("mouseleave", leave);
    row.addEventListener("focusin", focusIn);
    row.addEventListener("focusout", focusOut);
    document.addEventListener("keydown", key);
    return () => {
      row.removeEventListener("mouseover", over);
      row.removeEventListener("mouseenter", enter);
      row.removeEventListener("mouseleave", leave);
      row.removeEventListener("focusin", focusIn);
      row.removeEventListener("focusout", focusOut);
      document.removeEventListener("keydown", key);
    };
  }, []);

  // A row's button takes its width once the row holds focus or the pointer, and may cut a name only
  // then (X-1016), and a refetch may rename one: while either lasts, the names are read again whenever
  // their width or their text changes.
  const isActive = hint.focus || hint.hover;
  useEffect(() => {
    const el = ref.current;
    const row = el?.closest<HTMLElement>("[data-cut-row]");
    if (!isActive || !el || !row) return;
    const read = () =>
      setHint((h) => (h.focus || h.hover ? { ...h, cut: isCut(el), ...(h.focus ? cutList(row, el) : NO_LIST) } : h));
    const widths = new ResizeObserver(read);
    for (const name of row.querySelectorAll("[data-cut-text]")) widths.observe(name);
    const texts = new MutationObserver(read);
    texts.observe(row, { subtree: true, childList: true, characterData: true });
    return () => {
      widths.disconnect();
      texts.disconnect();
    };
  }, [isActive]);

  // While the row's list shows, only it shows; otherwise the hovered cut name.
  const open = hint.listed ? !!hint.list : hint.hover && (hint.cut || !!explanation);
  const lines = hint.list && hint.list.length > 1 ? hint.list : null;
  return (
    // Driven by the row alone: Radix's own trigger closes would hide it while the row is hovered.
    <Tooltip open={open}>
      <TooltipTrigger asChild>
        <span ref={ref} data-cut-text="" data-cut-label={label} data-cut-lines={maxLines} data-cut-explanation={explanation} className={cn(maxLines ? "line-clamp-2" : "truncate", className)} {...rest}>
          {children}
        </span>
      </TooltipTrigger>
      {/* Above the text: beside it, it would cover the row's amount (DEC-247). Below two lines,
          which sit under the row's name: above them it would hide the focused name. */}
      <TooltipContent side={maxLines ? "bottom" : "top"} align="start">
        {lines
          ? lines.map((item, i) => (
              <span key={i} className="block">
                {item.label ? `${item.label}: ${item.text}` : item.text}
              </span>
            ))
          : explanation
            ? [hint.cut && children, explanation].filter(Boolean).map((text, i) => (
                <span key={i} className="block">
                  {text}
                </span>
              ))
            : children}
      </TooltipContent>
    </Tooltip>
  );
}
