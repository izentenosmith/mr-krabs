import { useEffect, useSyncExternalStore } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { today } from "@/lib/period";

/** Timers stop while the Mac sleeps, and a window that kept focus is told nothing on waking. */
const LONGEST_WAIT = 60_000;

/** The next local midnight as the calendar gives it: a day with a clock change is not 24 hours. */
function untilMidnight() {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() - now.getTime();
}

/**
 * Calls `onChange` each time the local civil date changes while the app is open (Design/DEC-1047):
 * at midnight, or, after a sleep or a clock change, once the window takes focus or shows, or
 * within a minute. Returns how to stop.
 */
export function watchDay(onChange: () => void): () => void {
  let day = today();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const check = () => {
    clearTimeout(timer);
    timer = setTimeout(check, Math.min(untilMidnight(), LONGEST_WAIT));
    if (today() === day) return;
    day = today();
    onChange();
  };
  check();
  window.addEventListener("focus", check);
  document.addEventListener("visibilitychange", check);
  return () => {
    clearTimeout(timer);
    window.removeEventListener("focus", check);
    document.removeEventListener("visibilitychange", check);
  };
}

/** Today's civil date (`YYYY-MM-DD`), for what is drawn from it: a new day draws it again. */
export function useToday(): string {
  return useSyncExternalStore(watchDay, today);
}

/**
 * Reads everything again on a new day; what is not on screen waits until it is. A read its screen
 * froze (`staleTime: Infinity`) stays: the user is deciding on that very list. Mounted once, in the shell.
 */
export function useNewDayRefetch() {
  const qc = useQueryClient();
  useEffect(
    () =>
      watchDay(
        () =>
          void qc.invalidateQueries({
            predicate: (q) => !q.observers.some((o) => o.options.staleTime === Infinity),
          }),
      ),
    [qc],
  );
}
