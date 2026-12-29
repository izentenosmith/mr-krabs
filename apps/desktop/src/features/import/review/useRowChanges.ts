import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import type { ImportBatchDto } from "@mr-krabs/api-client";

import { useLockedWhileRunning, type Lock } from "../ImportProvider";
import { importQuery, keepBatch } from "../queries";
import { refreshReview } from "./queries";
import { useIsGone } from "./useIsGone";

/** The changes to a review's rows: one at a time (R5), and none while an import runs. */
export function useRowChanges(batchId: string, onChanged: () => void) {
  const qc = useQueryClient();
  const isGone = useIsGone(batchId);
  const [isSaving, setSaving] = useState(false);
  const whileRunning = useLockedWhileRunning();
  const lock: Lock = whileRunning.locked ? whileRunning : { locked: isSaving };

  /** Sends one change; `null` when it can't start, or the review is gone and the page says so. */
  const write = async <T extends { batch?: ImportBatchDto }>(call: () => Promise<T>) => {
    if (lock.locked) return null;
    setSaving(true);
    try {
      const answer = await call();
      if (answer.batch) await keepBatch(qc, answer.batch);
      else void qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey });
      onChanged();
      void refreshReview(qc, batchId);
      return answer;
    } catch (raw) {
      if (await isGone(raw)) return null;
      // What it was refused for may have changed, or only its answer failed.
      void refreshReview(qc, batchId);
      void qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey });
      throw raw;
    } finally {
      setSaving(false);
    }
  };
  return { write, isSaving, lock, whileRunning };
}
