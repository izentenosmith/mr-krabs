import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { observeElementRect, useVirtualizer, type Range } from "@tanstack/react-virtual";
import { useTranslation } from "react-i18next";
import { api, ApiError, type RuleApplyInput, type RuleApplyRowDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { CutText } from "@/components/CutText";
import { FormError } from "@/components/form/FormError";
import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { usePeriodNames } from "@/features/period/usePeriodNames";
import { LockedButton } from "@/features/recurring/LockedButton";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";
import { placedRows, withFocusedRow } from "@/lib/windowRows";

import type { RuleNames } from "./names";
import { Rows, type RowWindow } from "./RowList";
import { useDialogWrite } from "./useActionError";

export interface ApplyRuleDialogProps {
  ruleId: string;
  name: string;
  names: RuleNames;
  /** Applies it. `false`: the rule changed since the preview, so nothing was written. */
  onApply: (input: RuleApplyInput) => Promise<boolean>;
  /** The rule no longer exists. */
  onGone: () => void;
  onClose: () => void;
  onCloseAutoFocus?: (event: Event) => void;
}

const VIRTUALIZE_ABOVE = 50;
const ROW_HEIGHT = 53;
/** A body with no size yet (before layout) shows this much of the list, never none of it. */
const UNMEASURED_HEIGHT = 600;
const NO_ROWS: (RuleApplyRowDto & { id: string })[] = [];

/** `useWindowRows` for a list that scrolls inside `body`; `above` changes when what is above the list does. */
function useBodyRows(count: number, body: RefObject<HTMLDivElement | null>, above: unknown): RowWindow {
  const list = useRef<HTMLUListElement>(null);
  const virtual = count > VIRTUALIZE_ABOVE;
  const [scrollMargin, setScrollMargin] = useState(0);
  useLayoutEffect(() => {
    if (!virtual || !list.current || !body.current) return;
    setScrollMargin(list.current.getBoundingClientRect().top - body.current.getBoundingClientRect().top + body.current.scrollTop);
  }, [virtual, count, body, above]);
  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => body.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 10,
    scrollMargin,
    enabled: virtual,
    indexAttribute: "data-window-index",
    measureElement: (el: HTMLElement) => el.offsetHeight || ROW_HEIGHT,
    observeElementRect: (instance, cb) =>
      observeElementRect(instance, (rect) => cb({ ...rect, height: rect.height || UNMEASURED_HEIGHT })),
    // The row holding focus stays rendered (MASTER §7.3 R3).
    rangeExtractor: useCallback((range: Range) => withFocusedRow(range, list.current), []),
  });
  if (!virtual) return { ref: list, items: Array.from({ length: count }, (_, index) => ({ index, padBefore: 0 })), padBottom: 0 };
  return { ref: list, measureRow: virtualizer.measureElement, ...placedRows(virtualizer.getVirtualItems(), virtualizer.getTotalSize(), scrollMargin) };
}

/** pages/reglas.md "Aplicar a movimientos": what the rule would change, and only what is ticked. */
export function ApplyRuleDialog({ ruleId, name, names, onApply, onGone, onClose, onCloseAutoFocus }: ApplyRuleDialogProps) {
  const { t } = useTranslation();
  const id = useId();
  const title = useRef<HTMLHeadingElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const [busy, setBusy] = useState(false);
  const write = useDialogWrite();
  const [failure, setFailure] = useState<{ code: string; messageKey: string }>();
  /** Asked again each time Rust says the rule changed; each answer is its own list. */
  const [asked, setAsked] = useState(0);
  const [unticked, setUnticked] = useState<ReadonlySet<string>>(new Set());

  const preview = useQuery({
    queryKey: ["rulePreview", ruleId, id, asked],
    queryFn: () => api.rule.applyPreview({ ruleId }),
    // The list the user is ticking stays the one its token was made from.
    staleTime: Infinity,
    gcTime: 0,
  });
  const data = preview.data;
  const rows = useMemo(() => data?.rows.map((r) => ({ ...r, id: r.entryId })) ?? NO_ROWS, [data]);
  const list = useBodyRows(rows.length, body, asked);
  const ticked = rows.filter((r) => !unticked.has(r.id));

  const gone = preview.isError && ApiError.from(preview.error).code === "NOT_FOUND";
  useEffect(() => {
    if (gone) onGone();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when Rust says so
  }, [gone]);

  const toggle = (entryId: string) => {
    if (busy) return;
    setUnticked((s) => {
      const next = new Set(s);
      if (!next.delete(entryId)) next.add(entryId);
      return next;
    });
  };
  const apply = async () => {
    if (busy || !data || ticked.length === 0) return;
    setBusy(true);
    setFailure(undefined);
    try {
      const isDone = await write(async () => {
        try {
          return await onApply({ ruleId, entryIds: ticked.map((r) => r.id), token: data.token });
        } catch (raw) {
          if (ApiError.from(raw).code !== "NOT_FOUND") throw raw;
          onGone(); // it says so itself, also once this dialog is gone
          return true;
        }
      });
      if (isDone) return;
      setUnticked(new Set());
      setAsked((n) => n + 1);
      title.current?.focus();
    } catch (raw) {
      setFailure({ code: ApiError.from(raw).code, messageKey: answerCopyKey(raw) });
    } finally {
      setBusy(false);
    }
  };

  const nothing = data?.rows.length === 0;
  return (
    <Dialog open onOpenChange={(open) => open || busy || onClose()}>
      <DialogContent
        showCloseButton={false}
        aria-describedby={undefined}
        className="flex max-h-[calc(100vh-2rem)] flex-col sm:max-w-2xl"
        onCloseAutoFocus={onCloseAutoFocus}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          title.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle ref={title} tabIndex={-1} className="leading-tight break-words outline-none">
            {t("rules.apply.title", { name })}
          </DialogTitle>
        </DialogHeader>
        <div ref={body} aria-busy={preview.isPending || undefined} className="-mx-1 flex min-h-0 flex-col gap-3 overflow-y-auto px-1 text-sm">
          {asked > 0 && (
            // A new one each time, so it is announced again.
            <ErrorAlert key={asked}>
              <p>{t("rules.apply.ruleChanged")}</p>
            </ErrorAlert>
          )}
          {data ? (
            <>
              <p>{nothing ? t("rules.apply.nothing") : t("rules.apply.count", { count: rows.length })}</p>
              {!nothing && (
                <Rows window={list} items={rows} aria-label={t("rules.apply.title", { name })} className="shrink-0 rounded-md border">
                  {(row) => <ApplyRow row={row} names={names} checked={!unticked.has(row.id)} onToggle={() => toggle(row.id)} />}
                </Rows>
              )}
              {(data.reconciledCount > 0 || data.installmentCount > 0 || data.categoryKeptCount > 0) && (
                <div className="text-muted-foreground text-xs">
                  {data.reconciledCount > 0 && <p>{t("rules.apply.reconciled", { count: data.reconciledCount })}</p>}
                  {data.installmentCount > 0 && <p>{t("rules.apply.installments", { count: data.installmentCount })}</p>}
                  {data.categoryKeptCount > 0 && <p>{t("rules.apply.categoryKept", { count: data.categoryKeptCount })}</p>}
                </div>
              )}
            </>
          ) : preview.isError && !gone ? (
            isNotImplemented(preview.error) ? (
              <NotAvailable />
            ) : (
              <LoadError error={preview.error} onRetry={() => void preview.refetch()} />
            )
          ) : (
            <p className="text-muted-foreground">{t("shell.loading")}</p>
          )}
        </div>
        <FormError code={failure?.code} messageKey={failure?.messageKey} />
        <DialogFooter className="sm:items-center">
          {data && !nothing && (
            <div id={`${id}-notes`} className="text-muted-foreground text-xs sm:mr-auto">
              <p>{t("rules.apply.noUndo")}</p>
              {ticked.length === 0 && <p>{t("rules.apply.noneTicked")}</p>}
            </div>
          )}
          <LockedButton type="button" variant="outline" locked={busy} onClick={onClose}>
            {t(nothing ? "rules.close" : "rules.cancel")}
          </LockedButton>
          {data && !nothing && (
            <LockedButton
              type="button"
              locked={busy || ticked.length === 0}
              aria-busy={busy || undefined}
              aria-describedby={`${id}-notes`}
              onClick={() => void apply()}
            >
              {t("rules.apply.submit", { count: ticked.length })}
            </LockedButton>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** One transaction and what the rule would change in it. */
function ApplyRow({ row, names, checked, onToggle }: { row: RuleApplyRowDto; names: RuleNames; checked: boolean; onToggle: () => void }) {
  const { t } = useTranslation();
  const { dayShortYear } = usePeriodNames();
  const { category, memo, status } = row;
  const noMemo = t("rules.apply.noMemo");
  return (
    <label className="grid grid-cols-[1rem_6rem_minmax(0,1fr)_auto] items-start gap-x-3 p-2">
      <input type="checkbox" checked={checked} onChange={onToggle} className="accent-primary mt-0.5 size-4" />
      <span className="whitespace-nowrap tabular-nums">{dayShortYear(row.date)}</span> <CutText>{row.description}</CutText>{" "}
      <span className="text-right whitespace-nowrap tabular-nums">{row.amount.display}</span>{" "}
      <span className="text-muted-foreground col-span-2 col-start-3 text-xs break-words">
        {category && (
          <span className="block">
            {t("rules.apply.change", {
              before: category.beforeId === null ? "—" : names.category(category.beforeId).name,
              after: names.category(category.afterId).name,
            })}
          </span>
        )}
        {memo && <span className="block">{t("rules.apply.memo", { before: memo.before || noMemo, after: memo.after || noMemo })}</span>}
        {status && (
          <span className="block">
            {t("rules.apply.status", { before: t(`rules.status.${status.before}`), after: t(`rules.status.${status.after}`) })}
          </span>
        )}
      </span>
    </label>
  );
}
