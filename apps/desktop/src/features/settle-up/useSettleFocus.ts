import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ReceivableDto, SettleUpDto } from "@mr-krabs/api-client";

import { focusPageTitle } from "@/components/PageTitle";

import { focusKey, groupFocusOrder, isEven } from "./model";

/**
 * Where focus goes once the refetch after a save lands (settle-up.md Focus, R6). `landed` is set
 * by that save's own refetch, so a later dialog's close can't act on an earlier save's data.
 */
export type Goal = { type: "payment"; currency: string | undefined } | { type: "reimburse"; order: string[] };
type Target = Goal & { landed: boolean };

const byKey = (key: string) => document.querySelector<HTMLElement>(`[data-settle-focus="${CSS.escape(key)}"]`);

/** Focuses the first control found among `keys`, else the primary, else the title (R11 c–d). */
export function focusFirst(keys: readonly string[]) {
  for (const key of [...keys, focusKey.primary]) {
    const el = byKey(key);
    if (el) return el.focus();
  }
  focusPageTitle();
}

/**
 * Where focus goes on Liquidar cuentas (settle-up.md Focus; MASTER §7.3 R6, R10, R11): back to
 * a dialog's opener on close, to a save's target once its own refetch lands, and by the page's
 * order when a refetch the user did not cause removes the focused control. `opener` is the open
 * dialog's opener key, or null with no dialog.
 */
export function useSettleFocus(data: SettleUpDto | undefined, opener: string | null) {
  const [target, setTarget] = useState<Target | null>(null);
  /** False from a dialog's opening until its close has rested focus (R6). */
  const [focusReturned, setFocusReturned] = useState(true);
  const resting = useRef<Element | null>(null);
  const movedAway = useRef(false);
  /** The page control focus was last on (its focus key), for a refetch that removes it (R11). */
  const lastFocus = useRef<string | null>(null);
  const shownGroups = useRef<ReceivableDto[]>([]);

  /** Call as a dialog opens: a new dialog supersedes an earlier save's focus target (R5, R10). */
  const opening = () => {
    setFocusReturned(false);
    setTarget(null);
  };

  /** Radix gives focus back on close; the page decides where (R6, R11 b). */
  const closeFocus = (e: Event) => {
    e.preventDefault();
    const el = opener ? byKey(opener) : null;
    if (el) el.focus();
    else focusFirst([]); // the opener is gone: the primary, else the title (R11 c–d)
    const rest = document.activeElement;
    resting.current = rest;
    movedAway.current = false;
    rest?.addEventListener("blur", () => queueMicrotask(() => (movedAway.current ||= rest.isConnected)), { once: true });
    setFocusReturned(true);
  };

  /** Call as a save succeeds; call what it returns once that save's refetch has landed. */
  const saved = (goal: Goal) => {
    const mine: Target = { ...goal, landed: false };
    setTarget(mine);
    return () => setTarget((t) => (t === mine ? { ...mine, landed: true } : t));
  };

  // Once the refetch shows the result, focus moves to the target — only if it still rests where
  // the dialog put it, or that control was removed (focus fell to the body) (R10).
  useEffect(() => {
    if (!target?.landed || !focusReturned) return;
    setTarget(null);
    const active = document.activeElement;
    const rests = active === resting.current || (active === document.body && !movedAway.current);
    if (!rests) return;
    if (target.type === "payment") {
      const b = data?.balances.find((x) => x.currency === target.currency);
      focusFirst(target.currency && !isEven(b) ? [focusKey.settle(target.currency)] : []);
    } else focusFirst(target.order);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when a save's refetch lands
  }, [target, focusReturned]);

  // A refetch the user did not cause (sync, another window) removes the focused control: R11
  // with the page's targets (DEC-127 note). Only when focus was on that control.
  useLayoutEffect(() => {
    const before = shownGroups.current;
    shownGroups.current = data?.receivables ?? [];
    const key = lastFocus.current;
    if (!key || opener || target || document.activeElement !== document.body || byKey(key)) return;
    const group = focusKey.groupOf(key);
    focusFirst(group === undefined ? [] : groupFocusOrder(before, group).map(focusKey.reimburse));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when a refetch changes the data
  }, [data]);

  const onFocus = (e: { target: EventTarget }) => {
    lastFocus.current = (e.target as HTMLElement).closest?.("[data-settle-focus]")?.getAttribute("data-settle-focus") ?? null;
  };
  // Focus that leaves for nowhere (a click on blank page area) is no longer on a control, so a
  // later refetch removing that control moves nothing (R10). A control removed while focused
  // is disconnected by then, and its key is kept for the R11 fallback.
  const onBlur = (e: { target: EventTarget; relatedTarget: EventTarget | null }) => {
    const left = e.target as Element;
    if (e.relatedTarget) return;
    queueMicrotask(() => {
      if (left.isConnected && document.activeElement === document.body) lastFocus.current = null;
    });
  };

  return { opening, closeFocus, saved, sectionProps: { onFocus, onBlur } };
}
