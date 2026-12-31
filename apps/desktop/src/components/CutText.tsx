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
// The row whose keyboard focus shows a list, for a name that mounts in it later (a refetch, the end of a
// rename). Read from the document: a row with no name mounted has nothing listening in it.
let focusedRow: Element | null = null;
const FIELD = "input, select, textarea";
if (typeof document !== "undefined") {
  document.addEventListener("pointerdown", () => (pointerLast = true), true);
  document.addEventListener("mousedown", () => (pointerLast = true), true);
  document.addEventListener("keydown", () => (pointerLast = false), true);
  document.addEventListener("focusin", (e) => {
    const target = e.target as Element;
    const row = target.closest("[data-cut-row]");
    if (row !== focusedRow || target.matches(FIELD)) focusedRow = null;
    if (!pointerLast && !target.matches(FIELD)) focusedRow = row;
  }, true);
  document.addEventListener("focusout", (e) => {
    if (!focusedRow?.contains(e.relatedTarget as Node | null)) focusedRow = null;
  }, true);
}

/**
 * The row's cut names, in order, then its explanations, each said once (Design/DEC-1018). One name
 * alone holds the list: the focused grid cell's explained word, else the `pointed` one, else the
 * first name in the list.
 */
function cutList(row: HTMLElement, el: HTMLElement, pointed: Element | null): Item[] | null {
  const names = [...row.querySelectorAll<HTMLElement>("[data-cut-text]")];
  const cuts = names.filter(isCut);
  const inFocus = (n: Element) => !!cellOf(n)?.contains(document.activeElement);
  const explained = names.filter((n) => n.dataset.cutExplanation && (!cellOf(n) || inFocus(n) || n === pointed));
  const holder = explained.find(inFocus) ?? explained.find(cellOf) ?? cuts[0] ?? explained[0];
  if (holder !== el) return null;
  return [
    ...cuts.map((c) => ({ label: c.dataset.cutLabel ?? null, text: c.textContent ?? "" })),
    ...[...new Set(explained.map((n) => n.dataset.cutExplanation ?? ""))].map((text) => ({ label: null, text })),
  ];
}

type Item = { label: string | null; text: string };
/** `list`: on keyboard focus, the row's cut names, held by one of them alone (DEC-259). */
type Hint = { hover: boolean; focus: boolean; cut: boolean; list: Item[] | null };
const same = (a: Hint, b: Hint) =>
  a.hover === b.hover && a.focus === b.focus && a.cut === b.cut && JSON.stringify(a.list) === JSON.stringify(b.list);
const isCut = (el: Element) =>
  el.scrollWidth > el.clientWidth || (el.hasAttribute("data-cut-lines") && el.scrollHeight > el.clientHeight);

/**
 * A name that truncates with "…" and, when cut, shows its full text in a tooltip (MASTER §5.1,
 * DEC-247) above it, or below it when it takes two `lines` or is told to (`side`):
 * - the pointer shows only the tooltip of the name under it; in a row with a single name, anywhere
 *   on the row counts (DEC-256);
 * - keyboard focus anywhere in its row shows one tooltip above the first cut name, listing every
 *   cut name in the row, each labelled by its column (`label`) when it has one; a single cut name
 *   shows alone (DEC-259); in a `CUT_CELL`, an explanation joins only while its cell holds focus
 *   or its `word` the pointer, and the tooltip is then above that word (Design/DEC-1052); focus in a form field of the row
 *   (input, select) shows none (DEC-275);
 * - Escape closes it, wherever focus is.
 * Its row is the nearest ancestor spread with `CUT_ROW`.
 */
export function CutText({
  children,
  label,
  lines: maxLines,
  side = maxLines ? "bottom" : "top",
  explanation,
  word = false,
  className,
  ...rest
}: {
  /** Text, or text with an icon in it (`lines`). */
  children: ReactNode;
  /** The column's header ("Categoría"), for the keyboard-focus list of a row's cut names. */
  label?: string;
  /** Wraps to two lines before it truncates (pages/reglas.md). */
  lines?: 2;
  /** "bottom" in a two-line row whose name, on the first line, takes the focus (MASTER §5.1). */
  side?: "top" | "bottom";
  /** An explanatory hint (MASTER §5.1): shows whether or not the name is cut, after it. */
  explanation?: string;
  /** Not a name but a word beside an amount ("crédito"): it doesn't count among the row's names. */
  word?: boolean;
} & Omit<ComponentProps<"span">, "children">) {
  const ref = useRef<HTMLSpanElement>(null);
  // The row's word under the pointer: it shows only its own explanation, not the row's one name too.
  const pointed = useRef<Element | null>(null);
  const [hint, setHintState] = useState<Hint>({ hover: false, focus: false, cut: false, list: null });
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
    const alone = () => !word && row.querySelectorAll("[data-cut-text]:not([data-cut-word])").length === 1;
    const over = (e: Event) => {
      pointed.current = (e.target as Element).closest("[data-cut-word]");
      setHint((h) => ({
        ...h,
        hover: (alone() && !pointed.current) || el.contains(e.target as Node),
        cut: cut(),
        list: h.focus ? cutList(row, el, pointed.current) : null,
      }));
    };
    // The row's own mouseenter follows the mouseover of the name under the pointer: in a row with
    // several names it must not undo that hover (N-209).
    const enter = () => {
      if (alone() && !pointed.current) setHint((h) => ({ ...h, hover: true, cut: cut() }));
    };
    const leave = () => {
      pointed.current = null;
      setHint((h) => ({ ...h, hover: false, list: h.focus ? cutList(row, el, null) : null }));
    };
    const blurred = () => {
      if (focusedRow === row) focusedRow = null;
      setHint((h) => ({ ...h, focus: false, list: null }));
    };
    const focused = () => {
      setHint((h) => ({ ...h, focus: true, cut: cut(), list: cutList(row, el, pointed.current) }));
    };
    const focusIn = (e: FocusEvent) => {
      // A form field holds the user's typing: it opens no row tooltip, and closes one, whether
      // reached by keyboard or by a click (DEC-275).
      if ((e.target as Element).matches(FIELD)) blurred();
      else if (!pointerLast) focused();
      // A click moved focus inside a grid's row: the explanation of the cell it left goes.
      else if (row.querySelector("[data-cut-cell]")) blurred();
    };
    const focusOut = (e: FocusEvent) => {
      if (!row.contains(e.relatedTarget as Node | null)) blurred();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      blurred();
      setHint((h) => ({ ...h, hover: false }));
    };
    if (focusedRow === row && row.contains(document.activeElement)) focused();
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
  }, [word]);

  // A row's button takes its width once the row holds focus or the pointer, and may cut a name only
  // then (X-1016), and a refetch may rename one: while either lasts, the names are read again whenever
  // their width or their text changes.
  const isActive = hint.focus || hint.hover;
  useEffect(() => {
    const el = ref.current;
    const row = el?.closest<HTMLElement>("[data-cut-row]");
    if (!isActive || !el || !row) return;
    const read = () =>
      setHint((h) => {
        if (!h.focus && !h.hover) return h;
        // A focused control that is removed may send no focusout (WebKit).
        const focus = h.focus && row.contains(document.activeElement);
        return { ...h, focus, cut: isCut(el), list: focus ? cutList(row, el, pointed.current) : null };
      });
    const widths = new ResizeObserver(read);
    for (const name of row.querySelectorAll("[data-cut-text]")) widths.observe(name);
    const texts = new MutationObserver(read);
    texts.observe(row, { subtree: true, childList: true, characterData: true });
    return () => {
      widths.disconnect();
      texts.disconnect();
    };
  }, [isActive]);

  // While the row holds keyboard focus only its list shows; otherwise the hovered cut name.
  const open = hint.focus ? (hint.list?.length ?? 0) > 0 : hint.hover && (hint.cut || !!explanation);
  const lines = hint.focus && hint.list && hint.list.length > 1 ? hint.list : null;
  return (
    // Driven by the row alone: Radix's own trigger closes would hide it while the row is hovered.
    <Tooltip open={open}>
      <TooltipTrigger asChild>
        <span ref={ref} data-cut-text="" data-cut-label={label} data-cut-lines={maxLines} data-cut-explanation={explanation} data-cut-word={word ? "" : undefined} className={cn(maxLines ? "line-clamp-2" : "truncate", className)} {...rest}>
          {children}
        </span>
      </TooltipTrigger>
      {/* Above the text: beside it, it would cover the row's amount (DEC-247). Below two lines,
          which sit under the row's name: above them it would hide the focused name. The same goes
          for every name of a two-line row (`side`). */}
      <TooltipContent side={side} align="start">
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
