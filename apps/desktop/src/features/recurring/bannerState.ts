import { useSyncExternalStore } from "react";

/**
 * The launch banner's per-launch state (pages/recurring.md "Launch banner"): kept in memory
 * only, never stored or synced, so a new launch starts fresh.
 */
interface BannerState {
  /** "Ocultar aviso", or a visit to Recurrentes, in this launch. */
  dismissed: boolean;
  /** The status region was filled once in this launch. */
  announced: boolean;
}

let state: BannerState = { dismissed: false, announced: false };
const listeners = new Set<() => void>();

function set(next: Partial<BannerState>) {
  state = { ...state, ...next };
  listeners.forEach((l) => l());
}

export const launchBanner = {
  dismiss: () => state.dismissed || set({ dismissed: true }),
  markAnnounced: () => state.announced || set({ announced: true }),
  /** Tests: a fresh launch. */
  reset: () => set({ dismissed: false, announced: false }),
};

export function useLaunchBanner(): BannerState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}
