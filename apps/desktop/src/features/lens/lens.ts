import { useSyncExternalStore } from "react";
import type { View } from "@mr-krabs/api-client";

/**
 * The lens (MASTER §5.1, DEC-203 Q10): the view every lens page reads — Mío `personal`,
 * Hogar `household`, Todo `combined`. One per window (each window runs its own JS context),
 * kept on this Mac as a device preference like the language: never synced, never sent to
 * Rust as a setting. The first launch starts on Todo, so every screen reads as before M3.
 */
export const LENSES = ["personal", "household", "combined"] as const satisfies readonly View[];

const KEY = "mrk.lens";

export const isLens = (v: unknown): v is View => LENSES.includes(v as View);

let lens: View = "combined";
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Reads this Mac's stored lens (the window's start path). Unreadable storage → Todo. */
export function loadLensPreference(): void {
  let stored: string | null = null;
  try {
    stored = localStorage.getItem(KEY);
  } catch {
    // No storage: start on Todo.
  }
  setLensValue(isLens(stored) ? stored : "combined");
}

function setLensValue(next: View) {
  if (next === lens) return;
  lens = next;
  for (const l of listeners) l();
}

/** The user chose a lens in this window: switch at once and keep it for the next window. */
export function chooseLens(next: View): void {
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // Not persisted; the choice still holds for this window.
  }
  setLensValue(next);
}

/**
 * `placeholderData` for a lens read that keeps its previous answer while its other inputs
 * change (a chart window, the archived toggle) — but never across a lens switch: the region
 * swaps to "Cargando…" instead (MASTER §5.1 Late results, R9 c). The query key's last element
 * carries the `view`.
 */
export function keepPreviousInLens(view: View) {
  return <T>(previous: T | undefined, previousQuery?: { queryKey: readonly unknown[] }) =>
    (previousQuery?.queryKey.at(-1) as { view?: View } | undefined)?.view === view ? previous : undefined;
}

/** The window's current lens, as the `view` a lens page sends. */
export function useLens(): View {
  return useSyncExternalStore(subscribe, () => lens);
}
