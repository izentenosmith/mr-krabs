import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { Inbox, Plus } from "lucide-react";
import { toast } from "sonner";
import {
  api,
  ApiError,
  type OccurrenceDto,
  type RecurringRuleDto,
  type RecurringRuleInput,
  type RecurringSuggestionDto,
} from "@mr-krabs/api-client";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { notAvailableToast } from "@/components/report/notAvailableToast";
import { Button } from "@/components/ui/button";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { refreshAfterTxWrite } from "@/features/transactions/refresh";
import { useTxDialogData } from "@/features/transactions/useTxDialogData";
import { errorCopyKey, isNotImplemented } from "@/lib/api-errors";
import { focusPageTitle, takeTitleFocusRequest } from "@/lib/page-focus";

import { ConfirmDialog } from "./ConfirmDialog";
import { launchBanner } from "./bannerState";
import { PostDialog, type CandidatesState } from "./PostDialog";
import { candidatesQuery, occurrenceId, recurringKey, rulesQuery, sinceLastRunQuery } from "./queries";
import { RuleEditor, type EditorSource } from "./RuleEditor";
import { RulesTable } from "./RulesTable";
import { Loading, Section } from "./Section";
import { SinceLastRunList } from "./SinceLastRunList";
import { SuggestionsList } from "./SuggestionsList";
import { accountText } from "./text";

type Editor = { source: EditorSource; opener: HTMLElement };
type Confirm = { rule: RecurringRuleDto; opener: HTMLElement };
type OccurrenceDialog = { type: "post" | "skip"; occurrence: OccurrenceDto; index: number; opener: HTMLElement };
/** `hadItems`: the answer had suggestions (an emptied card says none are left). */
type Suggestions = { items: RecurringSuggestionDto[]; hadItems: boolean };

/** A focus move waiting for the screen to show the result (MASTER §7.3 R6, R10). */
/**
 * Where focus goes: `find` once the reads settle; `reveal` first brings an unrendered row in, and
 * says whether it scrolled.
 */
type Target = { find: () => HTMLElement | null; reveal?: () => boolean };
type FocusRequest = { target: Target; opener: HTMLElement | null };
/** A row scrolled into view renders a frame or more later: `find` is tried for a few. */
const FIND_FRAMES = 5;

const byData = (attr: string) => Array.from(document.querySelectorAll<HTMLElement>(`[${attr}]`));

/**
 * A failed refetch while a card shows data: the rows stay and it says so once (R9 a) — one
 * toast for the page's reads, once they have all settled and no dialog is waiting on them.
 */
function useRefetchFailureToast(qs: UseQueryResult[], quiet: boolean) {
  const { t } = useTranslation();
  const seen = useRef(qs.map((q) => q.errorUpdatedAt));
  const latest = useRef(qs);
  latest.current = qs;
  const settled = !quiet && qs.every((q) => !q.isFetching);
  const stamps = qs.map((q) => q.errorUpdatedAt).join();
  useEffect(() => {
    if (!settled) return;
    const now = latest.current;
    const failed = now.filter((q, i) => q.errorUpdatedAt !== seen.current[i] && q.isError && q.data !== undefined);
    seen.current = now.map((q) => q.errorUpdatedAt);
    if (failed[0]) toast.error(t(errorCopyKey(ApiError.from(failed[0].error).code)));
  }, [settled, stamps, t]);
}

/** An action outside a form failed (MASTER §7.2): the not-available toast, else its error copy. */
function actionErrorToast(t: TFunction, raw: unknown) {
  if (isNotImplemented(raw)) notAvailableToast(t);
  else toast.error(t(errorCopyKey(ApiError.from(raw).code)));
}

/** pages/recurring.md: Recurrentes — since last run, rules and detection (REQ-52). */
export function RecurringPage() {
  const { t } = useTranslation();
  const names = usePeriodNames();
  const qc = useQueryClient();
  const rules = useQuery(rulesQuery);
  const since = useQuery(sinceLastRunQuery);
  const txData = useTxDialogData();

  const title = useRef<HTMLHeadingElement>(null);
  const newRule = useRef<HTMLButtonElement>(null);
  const detectButton = useRef<HTMLButtonElement>(null);
  // Visiting Recurrentes hides the launch banner for this launch; content links land here (R13).
  useEffect(() => {
    launchBanner.dismiss();
    if (takeTitleFocusRequest()) title.current?.focus();
  }, []);

  const rulesNotAvailable = rules.isError && isNotImplemented(rules.error);
  const sinceNotAvailable = since.isError && isNotImplemented(since.error);
  const canCreate = !!rules.data;

  // ---- focus after results (R6, R10, R11) ----
  const [focusRequest, setFocusRequest] = useState<FocusRequest | null>(null);
  const settled = !rules.isFetching && !since.isFetching;
  useLayoutEffect(() => {
    if (!focusRequest || !settled) return;
    const { target, opener } = focusRequest;
    setFocusRequest(null);
    // After Radix's own close focus (it restores in a timeout too, F15).
    setTimeout(() => {
      const active = document.activeElement;
      // The page title is where focus rests when the opener is gone (restOn, R11 d).
      const untouched =
        !active || active === document.body || active === opener || active === title.current || !active.isConnected;
      if (!untouched) return; // the user moved focus meanwhile (R10)
      const scrolled = target.reveal?.() ?? false;
      const attempt = (left: number) => {
        const el = target.find();
        if (el) el.focus();
        else if (left > 0) requestAnimationFrame(() => attempt(left - 1));
        // The target is not shown (a failed refetch): focus rests on the opener, else the title.
        else if (opener?.isConnected) opener.focus();
        else focusPageTitle();
      };
      attempt(scrolled ? FIND_FRAMES : 0);
    }, 0);
  }, [focusRequest, settled]);
  const requestFocus = useCallback((target: Target | (() => HTMLElement | null), opener: HTMLElement | null) => {
    setFocusRequest({ target: typeof target === "function" ? { find: target } : target, opener });
  }, []);
  // The lists past 50 rows render only those near the window: targets go by data index.
  const revealRule = useRef<(index: number) => boolean>(null);
  const revealSince = useRef<(index: number) => boolean>(null);
  const latest = useRef({ rules: rules.data, since: since.data });
  latest.current = { rules: rules.data, since: since.data };
  /** A dialog closed: focus rests on its opener while the refetch runs, or the page title if the
   *  opener is gone (R6, R11 d); unless focus is already somewhere (a target placed, or the user
   *  moved it: R10). */
  const rest = (opener: HTMLElement) => {
    const active = document.activeElement;
    if (active && active !== document.body && active.isConnected) return;
    resting.current = opener;
    if (opener.isConnected) opener.focus();
    else focusPageTitle();
  };
  /** A dialog's `onCloseAutoFocus`, which Radix calls in a timeout after the dialog unmounts. */
  const restOn = (opener: HTMLElement) => (event: Event) => {
    event.preventDefault(); // Radix would focus a trigger these dialogs do not have: the body
    rest(opener);
  };
  /** The opener focus rests on, until focus goes anywhere else. */
  const resting = useRef<HTMLElement | null>(null);
  // A read that settles before the other can remove the opener's row (its occurrence posted, its
  // rule deleted): focus rests on the title then, never the body (R11 d), until the target.
  useLayoutEffect(() => {
    const opener = resting.current;
    if (opener && !opener.isConnected && document.activeElement === document.body) focusPageTitle();
  }, [rules.data, since.data]);
  const primaryOrTitle = () => (newRule.current && !newRule.current.disabled ? newRule.current : title.current);

  // ---- dialogs ----
  const [editor, setEditor] = useState<Editor | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [occurrenceDialog, setOccurrenceDialog] = useState<OccurrenceDialog | null>(null);
  const occurrenceWriting = useRef(false);
  useRefetchFailureToast([rules, since], !!occurrenceDialog);
  // The commit that removes a dialog already rests focus on its opener, before the browser paints
  // the body; Radix's close focus (restOn) only follows it. One dialog replacing another (the
  // editor's Eliminar opening its confirm) is not a close.
  const openerShown = editor?.opener ?? confirm?.opener ?? occurrenceDialog?.opener ?? null;
  const lastOpener = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const closed = lastOpener.current;
    lastOpener.current = openerShown;
    if (closed && !openerShown) rest(closed);
  });

  const ruleById = useMemo(() => new Map(rules.data?.map((r) => [r.id, r]) ?? []), [rules.data]);
  const accountsTextOf = useCallback(
    (ruleId: string) => {
      const rule = ruleById.get(ruleId);
      return rule ? accountText(t, rule.template) : undefined;
    },
    [ruleById, t],
  );

  const refreshRecurring = () => qc.invalidateQueries({ queryKey: recurringKey });

  // ---- detection ----
  const [suggestions, setSuggestions] = useState<Suggestions | null>(null);
  const [detecting, setDetecting] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const suggestionsCard = useRef<HTMLElement>(null);
  const detect = async () => {
    if (detecting) return; // R4: a second press does nothing
    setDetecting(true);
    try {
      const items = await api.recurring.detect({});
      if (!mounted.current) return; // left the page: dropped
      const hadFocus = !!suggestionsCard.current?.contains(document.activeElement);
      setSuggestions({ items, hadItems: items.length > 0 });
      if (hadFocus) requestFocus(() => detectButton.current, null);
    } catch (raw) {
      if (!mounted.current) return;
      actionErrorToast(t, raw);
    } finally {
      if (mounted.current) setDetecting(false);
    }
  };
  /** After a suggestion leaves: the next one's "Crear regla", else the previous, else Buscar patrones. */
  const suggestionTarget = (index: number) => () => {
    const buttons = byData("data-create");
    return buttons[index] ?? buttons[index - 1] ?? detectButton.current;
  };
  const removeSuggestion = (key: string) =>
    setSuggestions((s) => (s ? { ...s, items: s.items.filter((x) => x.key !== key) } : s));
  // R5: one Descartar at a time; R10: focus moves only if it is still on the pressed button.
  const [dismissing, setDismissing] = useState<string | null>(null);
  const dismiss = async (s: RecurringSuggestionDto, button: HTMLElement) => {
    if (dismissing) return;
    const index = suggestions?.items.findIndex((x) => x.key === s.key) ?? -1;
    setDismissing(s.key);
    try {
      await api.recurring.dismiss({ key: s.key });
      removeSuggestion(s.key);
      requestFocus(suggestionTarget(index), button);
    } catch (raw) {
      actionErrorToast(t, raw);
    } finally {
      setDismissing(null);
    }
  };

  // ---- editor ----
  const openEditor = (source: EditorSource, opener: HTMLElement) =>
    setEditor({ source, opener });
  const cancelEditor = () => {
    if (!editor) return;
    const { opener, source } = editor;
    setEditor(null);
    requestFocus(
      () => (opener.isConnected ? opener : source.type === "suggestion" ? detectButton.current : primaryOrTitle()),
      opener,
    );
  };
  const saveRule = async (input: RecurringRuleInput) => {
    if (!editor) return;
    const { source, opener } = editor;
    try {
      const saved = await api.recurring.upsert(input);
      setEditor(null);
      // Focus moves once the refetched list shows the result (R6); it rests on the opener meanwhile.
      await refreshRecurring();
      // The used suggestion leaves the card shown, whichever search it came from; focus goes to
      // the saved rule's name in Reglas, from Nueva regla and Crear regla alike (DEC-112, DEC-115).
      if (source.type === "suggestion") removeSuggestion(source.suggestion.key);
      requestFocus(
        {
          find: () => document.querySelector<HTMLElement>(`[data-rule-name="${CSS.escape(saved.id)}"]`),
          reveal: () => {
            const at = latest.current.rules?.findIndex((r) => r.id === saved.id) ?? -1;
            return at >= 0 && (revealRule.current?.(at) ?? false);
          },
        },
        opener,
      );
    } catch (raw) {
      if (source.type === "rule" && ApiError.from(raw).code === "NOT_FOUND") {
        // Deleted on the other device: close, refetch, say so; focus as after a delete.
        setEditor(null);
        toast.error(t("recurring.editor.gone"));
        const index = rules.data?.findIndex((r) => r.id === source.rule.id) ?? 0;
        await refreshRecurring();
        requestFocus(ruleAfterDelete(index), opener);
        return;
      }
      throw raw;
    }
  };

  // ---- delete ----
  /** The next rule's name, else the previous, else Nueva regla, else the title (R11 c, d). */
  const ruleAfterDelete = (index: number): Target => {
    const at = () => Math.min(index, (latest.current.rules?.length ?? 0) - 1);
    return {
      find: () =>
        at() < 0 ? primaryOrTitle() : document.querySelector<HTMLElement>(`[data-rule-index="${at()}"] [data-rule-name]`),
      reveal: () => at() >= 0 && (revealRule.current?.(at()) ?? false),
    };
  };
  const confirmDelete = async () => {
    if (!confirm) return;
    const { rule, opener } = confirm;
    try {
      await api.recurring.delete(rule.id);
    } catch (raw) {
      // Deleted on the other device counts as success.
      if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
    }
    const index = rules.data?.findIndex((r) => r.id === rule.id) ?? 0;
    setConfirm(null);
    setEditor(null);
    toast(t("recurring.deleteDialog.done"));
    await refreshRecurring();
    requestFocus(ruleAfterDelete(index), opener);
  };
  const cancelDelete = () => {
    if (!confirm) return;
    const { opener } = confirm;
    setConfirm(null);
    requestFocus(() => (opener.isConnected ? opener : primaryOrTitle()), opener);
  };

  // ---- since last run ----
  /** The first actionable row at or after `index`, else the last one before it (R11 c, d). */
  const sinceTarget = (index: number): Target => {
    const at = () => {
      const actionable = (latest.current.since ?? []).flatMap((o, i) => (o.actionable ? [i] : []));
      return actionable.find((i) => i >= index) ?? actionable.at(-1) ?? -1;
    };
    return {
      find: () =>
        at() < 0 ? primaryOrTitle() : document.querySelector<HTMLElement>(`[data-occurrence-index="${at()}"] [data-post]`),
      reveal: () => at() >= 0 && (revealSince.current?.(at()) ?? false),
    };
  };
  const openOccurrence = (type: "post" | "skip", occurrence: OccurrenceDto, opener: HTMLElement) => {
    if (occurrenceWriting.current) return; // R5: one write of a kind at a time
    const index = since.data?.findIndex((o) => occurrenceId(o) === occurrenceId(occurrence)) ?? 0;
    setOccurrenceDialog({ type, occurrence, index, opener });
  };
  const cancelOccurrence = () => {
    if (!occurrenceDialog) return;
    const { opener, index } = occurrenceDialog;
    setOccurrenceDialog(null);
    requestFocus(opener.isConnected ? () => opener : sinceTarget(index), opener);
  };
  /** Runs a post, link or skip; the answers of pages/recurring.md "Registrar", items 1–4. */
  const occurrenceWrite = async (write: () => Promise<unknown>, writesTx: boolean) => {
    if (!occurrenceDialog) return;
    const { occurrence, index, opener } = occurrenceDialog;
    const id = occurrenceId(occurrence);
    const done = async (message?: string) => {
      setOccurrenceDialog(null);
      occurrenceWriting.current = false; // answered: R5 holds only while the write is in flight
      if (message) toast.error(message);
      // An error answer already refetched the list (answers 1–3): only the rules are left. A
      // write that made a transaction refreshes every read it touched, the recurring ones too.
      const refetched = message
        ? qc.invalidateQueries({ queryKey: rulesQuery.queryKey })
        : writesTx
          ? refreshAfterTxWrite(qc)
          : refreshRecurring();
      // Asked for now, held until the reads settle: a later action's request (a Descartar
      // meanwhile) replaces it (R10).
      requestFocus(sinceTarget(index), opener);
      await refetched;
    };
    occurrenceWriting.current = true;
    try {
      await write();
      await done();
    } catch (raw) {
      const error = ApiError.from(raw);
      if (error.code !== "NOT_FOUND" && error.code !== "VALIDATION") throw raw;
      // Refetch first: the dialog stays locked until the list answers, so the stale row is gone
      // before focus moves. A failed refetch leaves the data shown (R9 a).
      const [fresh] = await Promise.all([
        since.refetch(),
        qc.invalidateQueries({ queryKey: [...recurringKey, "candidates"] }),
      ]);
      if (error.code === "NOT_FOUND") return await done(t("recurring.postDialog.notPending"));
      if (fresh.data && !fresh.data.some((o) => occurrenceId(o) === id)) {
        return await done(t(errorCopyKey("VALIDATION")));
      }
      throw raw;
    } finally {
      occurrenceWriting.current = false;
    }
  };

  const postOccurrence = occurrenceDialog?.type === "post" ? occurrenceDialog.occurrence : null;
  const candidates = useQuery({
    ...candidatesQuery({ ruleId: postOccurrence?.ruleId ?? "", occurrenceDate: postOccurrence?.date ?? "" }),
    enabled: !!postOccurrence,
  });
  // Only a first load that fails shows the line; a failed refetch keeps the group (R9 a).
  const candidatesState: CandidatesState = candidates.data
    ? { status: "ok", items: candidates.data }
    : candidates.isError
      ? { status: "failed" }
      : { status: "loading" };

  return (
    <section
      className="flex flex-col gap-6"
      onFocus={(e) => {
        if (e.target !== resting.current) resting.current = null;
      }}
    >
      <header className="flex h-11 items-center gap-3">
        <h2 ref={title} tabIndex={-1} className="text-xl font-semibold focus-visible:outline-hidden">
          {t("recurring.title")}
        </h2>
        <div className="ml-auto flex gap-2">
          <Button
            ref={detectButton}
            variant="outline"
            aria-disabled={detecting || undefined}
            aria-busy={detecting || undefined}
            onClick={() => void detect()}
          >
            {t("recurring.detect")}
          </Button>
          <Button ref={newRule} disabled={!canCreate} onClick={(e) => openEditor({ type: "new" }, e.currentTarget)}>
            <Plus aria-hidden />
            {t("recurring.newRule")}
          </Button>
        </div>
      </header>

      <Section label={t("recurring.sinceLastRun")} title={t("recurring.sinceLastRun")} busy={since.isFetching && !since.isPending}>
        {since.data ? (
          since.data.length === 0 ? (
            <p className="text-muted-foreground text-sm">{t("recurring.allClear")}</p>
          ) : (
            <SinceLastRunList
              occurrences={since.data}
              reveal={revealSince}
              accountsText={accountsTextOf}
              onPost={(o, opener) => openOccurrence("post", o, opener)}
              onSkip={(o, opener) => openOccurrence("skip", o, opener)}
            />
          )
        ) : sinceNotAvailable ? (
          <NotAvailable />
        ) : since.isError ? (
          <LoadError error={since.error} onRetry={() => void since.refetch()} />
        ) : (
          <Loading />
        )}
      </Section>

      <Section label={t("recurring.rules.title")} title={t("recurring.rules.title")} busy={rules.isFetching && !rules.isPending}>
        {rules.data ? (
          rules.data.length === 0 ? (
            <div className="text-muted-foreground flex flex-col items-center gap-2 py-6 text-center">
              <Inbox aria-hidden className="size-6" />
              <p className="text-sm">{t("recurring.rules.empty")}</p>
            </div>
          ) : (
            <RulesTable
              rules={rules.data}
              reveal={revealRule}
              onEdit={(rule, opener) => openEditor({ type: "rule", rule }, opener)}
              onDelete={(rule, opener) => setConfirm({ rule, opener })}
            />
          )
        ) : rulesNotAvailable ? (
          <NotAvailable />
        ) : rules.isError ? (
          <LoadError error={rules.error} onRetry={() => void rules.refetch()} />
        ) : (
          <Loading />
        )}
      </Section>

      {suggestions && (
        <Section
          ref={suggestionsCard}
          label={t("recurring.suggestions.title")}
          title={t("recurring.suggestions.title")}
          aside={t("recurring.suggestions.window")}
        >
          {suggestions.items.length > 0 ? (
            <SuggestionsList
              suggestions={suggestions.items}
              onCreate={(s, opener) => openEditor({ type: "suggestion", suggestion: s }, opener)}
              onDismiss={(s, button) => void dismiss(s, button)}
              dismissing={dismissing}
            />
          ) : (
            <p className="text-muted-foreground text-sm">
              {t(suggestions.hadItems ? "recurring.suggestions.noneLeft" : "recurring.suggestions.empty")}
            </p>
          )}
        </Section>
      )}

      {editor && (
        <RuleEditor
          key={editor.source.type === "rule" ? editor.source.rule.id : editor.source.type}
          source={editor.source}
          accounts={txData.accountOptions}
          categories={txData.categories}
          onCancel={cancelEditor}
          onCloseAutoFocus={restOn(editor.opener)}
          onSubmit={saveRule}
          onDelete={
            editor.source.type === "rule"
              ? ((rule) => (opener: HTMLElement) => setConfirm({ rule, opener }))(editor.source.rule)
              : undefined
          }
        />
      )}
      {confirm && (
        <ConfirmDialog
          title={t("recurring.deleteDialog.title", { name: confirm.rule.name })}
          body={t("recurring.deleteDialog.body")}
          cancelLabel={t("recurring.deleteDialog.cancel")}
          submitLabel={t("recurring.deleteDialog.submit")}
          destructive
          onCancel={cancelDelete}
          onCloseAutoFocus={restOn(confirm.opener)}
          onConfirm={confirmDelete}
        />
      )}
      {occurrenceDialog?.type === "post" && (
        <PostDialog
          occurrence={occurrenceDialog.occurrence}
          accountsText={accountsTextOf(occurrenceDialog.occurrence.ruleId)}
          candidates={candidatesState}
          onCancel={cancelOccurrence}
          onCloseAutoFocus={restOn(occurrenceDialog.opener)}
          onPost={(amount, date) =>
            occurrenceWrite(
              () =>
                api.recurring.post({
                  ruleId: occurrenceDialog.occurrence.ruleId,
                  occurrenceDate: occurrenceDialog.occurrence.date,
                  amount: { amount, currency: occurrenceDialog.occurrence.currency },
                  date,
                }),
              true,
            )
          }
          onLink={(entryId) =>
            occurrenceWrite(
              () =>
                api.recurring.link({
                  ruleId: occurrenceDialog.occurrence.ruleId,
                  occurrenceDate: occurrenceDialog.occurrence.date,
                  entryId,
                }),
              true,
            )
          }
        />
      )}
      {occurrenceDialog?.type === "skip" && (
        <ConfirmDialog
          title={t("recurring.skipDialog.title", {
            name: occurrenceDialog.occurrence.ruleName,
            date: names.dayShort(occurrenceDialog.occurrence.date),
          })}
          body={t("recurring.skipDialog.body")}
          cancelLabel={t("recurring.skipDialog.cancel")}
          submitLabel={t("recurring.skipDialog.submit")}
          onCancel={cancelOccurrence}
          onCloseAutoFocus={restOn(occurrenceDialog.opener)}
          onConfirm={() =>
            occurrenceWrite(
              () =>
                api.recurring.skip({
                  ruleId: occurrenceDialog.occurrence.ruleId,
                  occurrenceDate: occurrenceDialog.occurrence.date,
                }),
              false,
            )
          }
        />
      )}
    </section>
  );
}

