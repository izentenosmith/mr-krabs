import { useState, type KeyboardEvent } from "react";

export interface PlotKeyboardOptions<M extends { month: string }> {
  /** The window, oldest first. */
  months: M[];
  /** The stepper's month: where keyboard focus starts. */
  shownMonth: string;
  /** Enter on a focused month makes it the shown month. */
  onShowMonth: (month: string) => void;
  /** What the polite live region says for a month the keyboard reaches. */
  summary: (m: M) => string;
}

/**
 * dashboard.md's plot rules, shared by every month plot (Resumen's cash flow, Patrimonio): one
 * tab stop; ← → move the focused month, Home / End and ⌘← / ⌘→ jump to the ends, Enter makes
 * it the shown month, Esc hides the tooltip; hover shows a month too, before the keyboard's.
 */
export function usePlotKeyboard<M extends { month: string }>({ months, shownMonth, onShowMonth, summary }: PlotKeyboardOptions<M>) {
  const [focused, setFocused] = useState<string | null>(null);
  const [plotFocused, setPlotFocused] = useState(false);
  const [hidden, setHidden] = useState(false);
  const [hover, setHover] = useState<number | null>(null);
  /** The month last reached, with the amounts it had then, read out in the language shown. */
  const [announced, setAnnounced] = useState<M | null>(null);

  const indexOf = (month: string | null) => months.findIndex((m) => m.month === month);
  const focusedIndex = indexOf(focused) >= 0 ? indexOf(focused) : indexOf(shownMonth);
  // One band carries the guide and the tooltip: hover first, else the keyboard's focus.
  const active = hover ?? (plotFocused && !hidden && focusedIndex >= 0 ? focusedIndex : null);
  const activeMonth = active === null ? undefined : months[active];

  const moveTo = (index: number) => {
    const m = months[Math.max(0, Math.min(months.length - 1, index))];
    if (!m) return;
    setFocused(m.month);
    setHidden(false);
    setAnnounced(m);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const at = focusedIndex;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      if (e.metaKey) moveTo(e.key === "ArrowLeft" ? 0 : months.length - 1);
      else moveTo(at + (e.key === "ArrowLeft" ? -1 : 1));
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      moveTo(e.key === "Home" ? 0 : months.length - 1);
    } else if (e.key === "Escape") {
      setHidden(true);
    } else if (e.key === "Enter") {
      const m = months[at];
      if (m && m.month !== shownMonth) onShowMonth(m.month);
    }
  };

  return {
    active,
    activeMonth,
    announcement: announced ? summary(announced) : "",
    /** Spread on the plot's `role="group"` element. */
    plotProps: {
      tabIndex: 0,
      onFocus: () => {
        setPlotFocused(true);
        setHidden(false);
        setFocused(shownMonth);
      },
      onBlur: () => setPlotFocused(false),
      onKeyDown,
    },
    /** Spread on the Recharts chart. */
    chartMouseProps: {
      onMouseMove: (state: { activeTooltipIndex?: number | string | null } | undefined) => {
        const i = state?.activeTooltipIndex;
        setHover(i === undefined || i === null ? null : Number(i));
      },
      onMouseLeave: () => setHover(null),
    },
  };
}
