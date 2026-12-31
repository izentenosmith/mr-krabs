import { useEffect, useMemo, useRef, useState } from "react";
import { useMutation, useMutationState, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type ImportWorkbookDto, type ImportWorkbookUpdateInput } from "@mr-krabs/api-client";

import { notAvailableToast } from "@/components/report/notAvailableToast";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";

import { importsQuery, keepBatch, workbookQuery } from "../queries";
import { forgetRows } from "../review/queries";
import { useIsGone } from "../review/useIsGone";
import { type BookChange, controlOf, controlOfChange, inputOf, type LabelField, withChanges } from "./labels";

type Update = Omit<ImportWorkbookUpdateInput, "batchId">;
/** What waits its turn: a change, the rest of what the page sets, or nothing, which ends when those before it have. */
type Step = { change: BookChange } | { update: Update } | "wait";
const WAIT = "wait" satisfies Step;

const LABEL_FIELDS: readonly LabelField[] = ["categoryId", "accountId"];
/** The control that shows why a change was refused: the one Rust names, else the one that asked. */
function refusedControl(change: BookChange, error: ApiError) {
  const field = change.of === "label" && LABEL_FIELDS.find((f) => error.fields?.[`labels.0.${f}`]);
  return change.of === "label" && field ? controlOf(change.label, field) : controlOfChange(change);
}

/**
 * The changes of a workbook's page. Each is saved as it is made, one at a time and from what the one before left, so two
 * quick ones are both kept (pages/importar-planilla.md "Late results"). They go on after the page closes.
 */
export function useBookChanges(batchId: string, saved: ImportWorkbookDto | undefined) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const isGone = useIsGone(batchId);
  const isHere = useRef(false);
  useEffect(() => {
    isHere.current = true;
    return () => void (isHere.current = false);
  }, []);
  const mutationKey = ["import_workbook_update", batchId];
  /** Not the page's own: they go on after it closes, and are there when the user comes back. */
  const steps = useMutationState({ filters: { mutationKey, status: "pending" }, select: (m) => m.state.variables as Step });
  const [refused, setRefused] = useState<ReadonlyMap<string, ApiError>>(new Map());

  const { mutateAsync } = useMutation({
    mutationKey,
    scope: { id: "import_workbook_update" },
    mutationFn: async (step: Step) => {
      if (step === "wait") return;
      const query = workbookQuery(batchId);
      const read = () => qc.fetchQuery({ ...query, staleTime: 0, retry: false });
      try {
        const now = qc.getQueryData<ImportWorkbookDto>(query.queryKey) ?? (await read());
        const answer = await api.importWorkbook.update({ batchId, ...("change" in step ? inputOf(now, step.change) : step.update) });
        // A reading that began before it would bring the old amounts back (R9).
        await qc.cancelQueries({ queryKey: query.queryKey });
        qc.setQueryData(query.queryKey, answer);
        await keepBatch(qc, answer.batch);
        forgetRows(qc, batchId);
        void qc.invalidateQueries({ queryKey: importsQuery.queryKey });
      } catch (raw) {
        // What it was refused for may have changed, or only its answer failed: the next one starts from what there is.
        await qc.cancelQueries({ queryKey: query.queryKey });
        await read().catch(() => {});
        throw raw;
      }
    },
  });

  /** Says why it failed where the user is now; what is left is for the page to show. */
  const explain = async (raw: unknown): Promise<ApiError | null> => {
    const error = ApiError.from(raw);
    if (isNotImplemented(error)) notAvailableToast(t);
    else if (!isHere.current) toast.error(t(answerCopyKey(error)));
    else if (!(await isGone(error))) return error;
    return null;
  };

  const change = async (next: BookChange) => {
    /** What an earlier one there was refused for is no longer about what the user chose. */
    const forget = () => setRefused((all) => new Map([...all].filter(([control]) => (next.of === "month" ? control !== next.period : !control.endsWith(` ${next.label}`)))));
    forget();
    try {
      await mutateAsync({ change: next });
      forget();
    } catch (raw) {
      const error = await explain(raw);
      if (error) setRefused((all) => new Map(all).set(refusedControl(next, error), error));
    }
  };

  /** Once every change made so far has its answer: the workbook as it is then, or `null` when one of them wasn't saved. */
  const settled = async (): Promise<ImportWorkbookDto | null> => {
    const before = qc.getMutationCache().findAll({ mutationKey, status: "pending" });
    if (before.length > 0) await mutateAsync(WAIT);
    if (before.some((m) => m.state.status === "error")) return null;
    return qc.getQueryData<ImportWorkbookDto>(workbookQuery(batchId).queryKey) ?? null;
  };

  const waiting = useMemo(() => steps.flatMap((s) => (s !== "wait" && "change" in s ? [s.change] : [])), [steps]);
  const busy = useMemo(() => new Set(waiting.map(controlOfChange)), [waiting]);
  const shown = useMemo(() => saved && withChanges(saved, waiting), [saved, waiting]);
  return {
    /** The workbook as the user left it, with what isn't saved yet. */
    shown,
    /** The controls whose change isn't saved yet. */
    busy,
    /** Why the last change of each control was refused. */
    refused,
    change,
    /** Saves the rest of what the page sets; rejects with Rust's reason. */
    save: (update: Update) => mutateAsync({ update }),
    settled,
    explain,
    isHere,
  };
}

export type BookChanges = ReturnType<typeof useBookChanges>;
