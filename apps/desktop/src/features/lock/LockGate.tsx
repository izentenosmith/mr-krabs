import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useQueryClient, type Query, type QueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, type LockStatusDto } from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import { StatusScreen } from "@/features/shell/StatusScreen";
import { isRefusedByLock } from "@/lib/api-errors";
import { rereadAll } from "@/lib/query-client";

import { LockScreen } from "./LockScreen";

const OPEN: LockStatusDto = { state: "unlocked", problem: null };

/**
 * The app behind its lock (REQ-909, pages/lock.md). Rust is what refuses; this shows it. Nothing of the app is
 * read before the first approval. Later locks hide it and keep it, so that what was typed isn't lost.
 */
export function LockGate({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const [status, setStatus] = useState<LockStatusDto>();
  const timesHeard = useRef(0);
  useEffect(
    () =>
      api.lock.onStatus((next) => {
        timesHeard.current++;
        setStatus((now) => {
          // It can't be asked: what follows says why, as without a lock.
          if (!next) return now ?? OPEN;
          return now?.state === next.state && now.problem === next.problem ? now : next;
        });
      }),
    [],
  );
  const isLocked = !!status && status.state !== "unlocked";
  const [hasOpened, setHasOpened] = useState(false);
  if (status?.state === "unlocked" && !hasOpened) setHasOpened(true);

  const wasLocked = useRef(false);
  useLayoutEffect(() => {
    if (isLocked) {
      wasLocked.current = true;
      dropToasts();
      // One that is being asked by hand (a transaction to open) goes on: dropped, it would end as an error.
      qc.removeQueries({ type: "inactive", fetchStatus: "idle" });
      return forgetRefusals(qc);
    }
    if (!wasLocked.current) return;
    wasLocked.current = false;
    dropToasts(); // those of what ended well meanwhile
    rereadAll(qc);
  }, [isLocked, qc]);

  const unlock = async () => {
    setStatus({ state: "asking", problem: null });
    const failed = (): LockStatusDto => ({ state: "locked", problem: "notAnswering" });
    let answer = await api.lock.unlock().catch(failed);
    // It may have locked again since: the page waits for an answer that nothing newer was heard after.
    let heard: number | undefined;
    while (answer.state === "unlocked" && heard !== timesHeard.current) {
      heard = timesHeard.current;
      answer = await api.lock.status().catch(failed);
    }
    setStatus(answer);
  };

  return (
    <>
      {!status && (
        <StatusScreen busy>
          <p className="text-muted-foreground text-sm">{t("shell.loading")}</p>
        </StatusScreen>
      )}
      {hasOpened && children}
      {/* Without it a toast waits, and its time doesn't run: an error shows after unlocking. */}
      {hasOpened && !isLocked && <Toaster />}
      {isLocked && <LockScreen status={status} onUnlock={() => void unlock()} />}
    </>
  );
}

/** All but the errors. An undo that outlived the lock would offer what is no longer on screen. */
function dropToasts() {
  for (const shown of toast.getToasts()) {
    if (!("type" in shown && shown.type === "error")) toast.dismiss(shown.id);
  }
}

/** A read refused by the lock didn't fail: it goes back to what it had, to be read again after unlocking. */
function forgetRefusals(qc: QueryClient) {
  const forget = (query: Query) => {
    if (!query.state.error || !isRefusedByLock(query.state.error)) return;
    // With nothing to go back to, reading it again is enough.
    if (query.state.data !== undefined) query.setState({ status: "success", error: null });
  };
  const cache = qc.getQueryCache();
  cache.getAll().forEach(forget);
  return cache.subscribe((event) => {
    if (event.type === "updated" && event.action.type === "error") forget(event.query);
  });
}
