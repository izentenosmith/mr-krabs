import { useSyncExternalStore } from "react";

import { currentMonth } from "@/lib/period";

/**
 * The shown month, one per window, shared by Presupuesto, Calendario and Resumen (MASTER
 * §5.4). Each window runs its own JS context, so a module-level value is per window; it is
 * not persisted.
 */
let shown = currentMonth();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function setShownMonth(month: string) {
  if (month === shown) return;
  shown = month;
  for (const l of listeners) l();
}

/** `[month, setMonth]` for the window's shown month (`YYYY-MM`). */
export function useShownMonth(): [string, (month: string) => void] {
  const month = useSyncExternalStore(subscribe, () => shown);
  return [month, setShownMonth];
}
