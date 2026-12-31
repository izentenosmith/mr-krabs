import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, type ImportBatchDto, type ImportRowDto, type ImportRowPatch, type ImportRowSelection, type ImportRowsChangeDto, type ImportSides, type SplitInput } from "@mr-krabs/api-client";

import { ignoredQuery } from "@/features/rules/queries";

import { useLockedWhileRunning, type Lock } from "../ImportProvider";
import { importQuery, keepBatch, rowChangesKey } from "../queries";
import { refreshReview, resolveName } from "./queries";
import { useIsGone } from "./useIsGone";

/** The changes to a review's rows: one at a time (R5), and none while an import runs. */
export function useRowChanges(batchId: string, onChanged: () => void) {
  const qc = useQueryClient();
  const isGone = useIsGone(batchId);
  const [isSaving, setSaving] = useState(false);
  const whileRunning = useLockedWhileRunning();
  const lock: Lock = whileRunning.locked ? whileRunning : { locked: isSaving };

  // The workbook's page looks at it: the user may go there before the answer.
  const { mutateAsync } = useMutation({
    mutationKey: rowChangesKey(batchId),
    mutationFn: async (call: () => Promise<{ batch?: ImportBatchDto }>) => {
      const answer = await call();
      if (answer.batch) await keepBatch(qc, answer.batch);
      return answer;
    },
  });

  /** The rows are others now, here or because of a rule: everything that shows them is read again. */
  const changed = async (batch?: ImportBatchDto) => {
    onChanged();
    void refreshReview(qc, batchId);
    if (!batch) await qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey });
  };
  /** Sends one change; `null` when it can't start, or the review is gone and the page says so. */
  const write = async <T extends { batch?: ImportBatchDto }>(call: () => Promise<T>, isChoice = true) => {
    if (lock.locked) return null;
    setSaving(true);
    try {
      const answer = isChoice ? ((await mutateAsync(call)) as T) : await call();
      await changed(answer.batch); // with no batch, the counts are the old ones until then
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

  const update = (rows: ImportRowSelection, patch: ImportRowPatch) => write(() => api.import.updateRows({ batchId, rows, patch }));
  /** `null` stops sharing; `isUsual` left out keeps the account's usual split as it is. */
  const share = (rows: ImportRowSelection, split: SplitInput | null, isUsual?: boolean) =>
    write(() => api.import.shareRows({ batchId, rows, split, ...(isUsual !== undefined && { isUsual }) }));
  /** Sends the file's own text, which is what Rust learned from. */
  const ignoreSuggestion = ({ fileDescription, categoryId }: ImportRowDto) =>
    write(async (): Promise<Pick<ImportRowsChangeDto, "askedAgain"> & { batch?: ImportBatchDto }> => {
      await api.suggestion.ignore({ description: fileDescription, categoryId: categoryId! });
      void qc.invalidateQueries({ queryKey: ignoredQuery.queryKey });
      return { askedAgain: [] };
    }, false);
  const resolve = (name: string, appliesTo: ImportSides, categoryId: string) => write(() => resolveName(batchId, name, appliesTo, categoryId));
  return { update, share, ignoreSuggestion, resolve, changed, isSaving, lock, whileRunning };
}
