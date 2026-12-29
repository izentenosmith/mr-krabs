import { useEffect, useSyncExternalStore } from "react";
import { useRouter, useRouterState } from "@tanstack/react-router";

import { keysHeld } from "./keysHeld";

const PAGE = "/transactions";

/**
 * ⌘N asked for a new transaction and Transacciones has not opened it yet. Kept in memory, not in
 * the URL or the history entry, so neither Back nor a reload opens the dialog again.
 */
let asked = false;
const listeners = new Set<() => void>();

function setAsked(next: boolean) {
  asked = next;
  for (const l of listeners) l();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export const useNewTxAsked = () => useSyncExternalStore(subscribe, () => asked);

/** True once per ⌘N, and only if nothing else (a dialog, a menu, a field) took the keys meanwhile. */
export function takeNewTx(): boolean {
  if (!asked) return false;
  setAsked(false);
  return !newTxHeld(document.activeElement);
}

const newTxHeld = (target: EventTarget | null) => keysHeld(target) || !!document.querySelector('[role="menu"]');

/** ⌘N, anywhere in the shell: Transacciones, with its new transaction dialog open (MASTER §5, DEC-1035). */
export function useNewTxKey() {
  const router = useRouter();
  useEffect(() => {
    const onPage = () => router.state.location.pathname === PAGE;
    const onKey = async (e: KeyboardEvent) => {
      if (e.key.toLowerCase() !== "n" || !e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.repeat) return;
      if (newTxHeld(e.target)) return;
      e.preventDefault();
      if (!onPage()) await router.navigate({ to: PAGE });
      if (onPage()) setAsked(true); // else another navigation won
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [router]);

  // Leaving before it opened drops it.
  const path = useRouterState({ select: (s) => s.location.pathname });
  useEffect(() => {
    if (path !== PAGE && asked) setAsked(false);
  }, [path]);
}
