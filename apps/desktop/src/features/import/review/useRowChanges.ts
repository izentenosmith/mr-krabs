import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ApiError, type ImportRowsChangeDto } from "@mr-krabs/api-client";

import { useLockedWhileRunning, type Lock } from "../ImportProvider";
import { importQuery } from "../queries";
import { refreshReview } from "./queries";

/** The changes to a review's rows: one at a time (R5), and none while an import runs. */
export function useRowChanges(batchId: string, onChanged: () => void) {
  const qc = useQueryClient();
  const [isSaving, setSaving] = useState(false);
  const whileRunning = useLockedWhileRunning();
  const lock: Lock = whileRunning.locked ? whileRunning : { locked: isSaving };

  /** Sends one change; `null` when it can't start, or the review is gone and the page says so. */
  const write = async (call: () => Promise<ImportRowsChangeDto>) => {
    if (lock.locked) return null;
    setSaving(true);
    try {
      const answer = await call();
      if (answer.batch) qc.setQueryData(importQuery(batchId).queryKey, answer.batch);
      else void qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey });
      onChanged();
      void refreshReview(qc, batchId);
      return answer;
    } catch (raw) {
      if (ApiError.from(raw).code === "NOT_FOUND") {
        const isOpen = await qc.fetchQuery({ ...importQuery(batchId), staleTime: 0, retry: false }).then(
          (now) => now.status === "staged",
          (again: unknown) => ApiError.from(again).code !== "NOT_FOUND",
        );
        if (!isOpen) return null;
      }
      throw raw;
    } finally {
      setSaving(false);
    }
  };
  return { write, isSaving, lock, whileRunning };
}
