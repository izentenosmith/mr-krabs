import { useSyncExternalStore } from "react";

export type ViewMode = "chart" | "table";

/**
 * A chart card's "Gráfico | Tabla" choice, kept per window (dashboard.md, net-worth.md): it
 * survives leaving and returning to the page, like the shown month. One store per card.
 */
export function createViewModeStore(initial: ViewMode = "chart") {
  let mode = initial;
  const listeners = new Set<() => void>();
  const set = (next: ViewMode) => {
    mode = next;
    for (const l of listeners) l();
  };
  const useViewMode = (): [ViewMode, (next: ViewMode) => void] => [
    useSyncExternalStore(
      (l) => (listeners.add(l), () => listeners.delete(l)),
      () => mode,
    ),
    set,
  ];
  return { set, useViewMode };
}
