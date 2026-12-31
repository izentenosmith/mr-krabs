import { useEffect, useMemo, useRef, useState } from "react";
import { type Mutation, useMutation, useMutationState, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api, ApiError, type ImportWorkbookDto, type ImportWorkbookUpdateInput } from "@mr-krabs/api-client";

import { notAvailableToast } from "@/components/report/notAvailableToast";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";

import { bookChangesKey, bookRereadKey, importQuery, importsQuery, keepBatch, workbookQuery } from "../queries";
import { refreshRows } from "../review/queries";
import { useIsGone } from "../review/useIsGone";
import { type BookChange, controlOf, controlOfChange, controlsOf, inputOf, type LabelField, withChanges } from "./labels";

type Update = Omit<ImportWorkbookUpdateInput, "batchId">;
/** What waits its turn: a change, the rest of what the page sets, or nothing, which ends when those before it have. */
type Step = { change: BookChange } | { update: Update } | "wait";
const WAIT = "wait" satisfies Step;

/** Why a change was refused: `at` the control that says so, `of` the one that asked. */
type Refusal = { at: string; of: string; error: ApiError };

/** The default account, among the controls. */
const ACCOUNT = "account";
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
  const mutationKey = bookChangesKey(batchId);
  /** Not the page's own: they go on after it closes, and are there when the user comes back. */
  const steps = useMutationState({ filters: { mutationKey, status: "pending" }, select: (m) => m.state.variables as Step });
  const [refusals, setRefusals] = useState<readonly Refusal[]>([]);

  const { mutate: readAgain } = useMutation({
    mutationKey: bookRereadKey(batchId),
    mutationFn: () => Promise.all([qc.invalidateQueries({ queryKey: importQuery(batchId).queryKey }), refreshRows(qc, batchId)]),
  });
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
        void qc.invalidateQueries({ queryKey: importsQuery.queryKey });
        await refreshRows(qc, batchId); // the user may be on the review by now: it waits for the rows this leaves
      } catch (raw) {
        // What it was refused for may have changed, or only its answer failed: the next one starts from what there is.
        await qc.cancelQueries({ queryKey: query.queryKey });
        const now = await read().catch(() => null);
        if (now) {
          await keepBatch(qc, now.batch);
          await refreshRows(qc, batchId);
        } else {
          // Nothing answers: that is told now, and the review waits for what it reads again.
          readAgain();
        }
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
    const controls = controlsOf(next);
    const forget = () => setRefusals((all) => all.filter((r) => !controls.includes(r.at) && !controls.includes(r.of)));
    forget();
    try {
      await mutateAsync({ change: next });
      forget();
    } catch (raw) {
      const error = await explain(raw);
      if (!error) return;
      const at = refusedControl(next, error);
      setRefusals((all) => [...all.filter((r) => r.at !== at), { at, of: controlOfChange(next), error }]);
    }
  };

  /**
   * Once every change made so far has its answer: the workbook as it is then, or `null` when one wasn't saved and nothing
   * saved after it took its place. The page is locked meanwhile, but a category created from one the user left may still
   * arrive: its change is waited for too.
   */
  const settled = async (): Promise<ImportWorkbookDto | null> => {
    const made: Mutation[] = [];
    for (;;) {
      // Another wait isn't waited for: two would wait for each other.
      const pending = qc.getMutationCache().findAll({ mutationKey, status: "pending", predicate: (m) => m.state.variables !== WAIT });
      if (pending.length === 0) break;
      made.push(...pending);
      await mutateAsync(WAIT);
    }
    /** What was last refused: a control, or the default account. */
    const left = new Set<string>();
    for (const { state } of made) {
      const step = state.variables as Step;
      if (step === "wait") continue;
      const [of, settles] = "change" in step ? [controlOfChange(step.change), controlsOf(step.change)] : step.update.accountId ? [ACCOUNT, [ACCOUNT]] : [null, []];
      if (of !== null && state.status === "error") left.add(of);
      else settles.forEach((control) => left.delete(control));
    }
    if (left.size > 0) return null;
    return qc.getQueryData<ImportWorkbookDto>(workbookQuery(batchId).queryKey) ?? null;
  };

  const isWaiting = steps.some((s) => s === "wait" || ("update" in s && s.update.isPrepared));
  const waiting = useMemo(() => steps.flatMap((s) => (s !== "wait" && "change" in s ? [s.change] : [])), [steps]);
  const busy = useMemo(() => new Set(waiting.map(controlOfChange)), [waiting]);
  const refused = useMemo(() => new Map(refusals.map((r) => [r.at, r.error])), [refusals]);
  const shown = useMemo(() => saved && withChanges(saved, waiting), [saved, waiting]);
  return {
    /** The workbook as the user left it, with what isn't saved yet. */
    shown,
    /** What is being saved is waited for, or the review is being prepared: also when who asked has left and come back. */
    isWaiting,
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
