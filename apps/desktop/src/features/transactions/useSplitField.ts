import { useEffect, useRef, useState } from "react";
import { ApiError, type FieldErrors, type MemberDto } from "@mr-krabs/api-client";

import { alertMessage, partErrors, toSplitInput, wholeSplitMessage, type SplitState } from "./splitForm";

/** A split refusal's reason (`errors.field.<reason>` on `split`, K1). */
const splitReason = (e: ApiError) => e.fields?.split?.replace(/^errors\.field\./, "");

export interface SplitRefusalOptions {
  /** A whole-split reason the form shows itself (a field, a focus move): return true when handled. */
  onReason?: (reason: string) => boolean;
  /** The form-level message key for a whole-split reason; `wholeSplitMessage` by default. */
  message?: (reason: string) => string;
}

/**
 * The split a form edits (pages/transactions.md "M3: split editor"), shared by the transaction
 * dialog and the rule editor (DEC-202 Q8): the state, the split it opened with, members that
 * answer late, and what a refused save shows — per-part errors under their rows with a focus
 * bump, or form-level messages (i18n keys). Presentational: Rust computes and refuses.
 */
export function useSplitField(members: MemberDto[], seed: (members: MemberDto[]) => SplitState) {
  const [split, setSplit] = useState<SplitState>(() => seed(members));
  // The split the form opened with: its values come back when its mode is chosen again.
  const [stored, setStored] = useState(() => {
    const opened = seed(members);
    return opened.on ? opened : undefined;
  });
  // Members that answer after the form opened (app_bootstrap was pending) get their rows, in the
  // split on screen and in the one it opened with (R1 F14).
  const seedRef = useRef(seed);
  seedRef.current = seed;
  useEffect(() => {
    const withMissing = (s: SplitState) => {
      const missing = members.filter((m) => !s.rows.some((r) => r.memberId === m.id));
      if (missing.length === 0) return s;
      const seeded = seedRef.current(missing).rows.filter((r) => r.memberId);
      return { ...s, rows: [...s.rows, ...seeded] };
    };
    setSplit(withMissing);
    setStored((s) => s && withMissing(s));
  }, [members]);
  // Form-level split messages (i18n keys): a whole-split refusal, or parts no longer on screen.
  const [messages, setMessages] = useState<string[]>([]);
  // A refused save's per-part errors (X-206), until the split changes; the bump moves focus.
  const [savePartErrors, setSavePartErrors] = useState<Record<string, string>>({});
  const [focusError, setFocusError] = useState(0);
  // The split on screen now: a refusal answers the split that was sent, which may have changed.
  const latest = useRef(split);
  latest.current = split;

  /** Forgets the previous save's answer (a new save, or the switch moved). */
  const clearRefusal = () => {
    setMessages([]);
    setSavePartErrors({});
  };
  const change = (next: SplitState) => {
    setSavePartErrors({});
    setSplit(next);
  };
  const setOn = (on: boolean) => {
    clearRefusal();
    setSplit((s) => ({ ...s, on }));
  };
  /** Rows Rust names: a refused save's, then the live preview's (`previewFields`). */
  const rowErrors = (payerId: string | null, previewFields?: FieldErrors | null) => ({
    ...(previewFields ? partErrors(previewFields, split, payerId) : {}),
    ...savePartErrors,
  });

  /**
   * Shows a save's refusal of `sent` on the split side; answers whether it was one. A part Rust
   * names goes under its row with focus on its input while that split is still on screen
   * (transactions.md Focus); otherwise the message goes in the form and focus stays.
   */
  const refused = (raw: unknown, sent: SplitState, payerId: string | null, options: SplitRefusalOptions = {}) => {
    const error = ApiError.from(raw);
    const reason = error.code === "VALIDATION" ? splitReason(error) : undefined;
    const named = error.code === "VALIDATION" && sent.on ? partErrors(error.fields, sent, payerId) : {};
    const now = latest.current;
    // Same rows (a row removed and added again has a new key) and the same input.
    const sentShown =
      now.on &&
      Object.keys(named).every((key) => now.rows.some((r) => r.key === key)) &&
      JSON.stringify(toSplitInput(now, payerId)) === JSON.stringify(toSplitInput(sent, payerId));
    const partKeys = [...new Set(Object.values(named).map(alertMessage))];
    if (partKeys.length > 0 && sentShown) {
      setSavePartErrors(named);
      setFocusError((n) => n + 1);
      return true;
    }
    if (reason && options.onReason?.(reason)) return true;
    if (partKeys.length > 0) {
      setMessages(partKeys);
      return true;
    }
    if (reason) {
      setMessages([(options.message ?? wholeSplitMessage)(reason)]);
      return true;
    }
    return false;
  };

  return { split, stored, change, setOn, messages, setMessages, clearRefusal, rowErrors, focusError, refused };
}
