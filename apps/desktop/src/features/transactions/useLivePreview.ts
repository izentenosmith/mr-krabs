import { useEffect, useRef, useState } from "react";
import { ApiError, type FieldErrors } from "@mr-krabs/api-client";

/** pages/transactions.md "Preview": asked 300 ms after the last change, never per keystroke. */
export const PREVIEW_DEBOUNCE_MS = 300;

/**
 * A live preview's state. `busy` marks an answer kept on screen while the one for newer input
 * is asked; `last` is the last good answer, kept under a refusal (the split editor shows it).
 */
export type LivePreview<D> =
  | { status: "empty" }
  | { status: "ready"; data: D; busy: boolean }
  | { status: "invalid" | "notAvailable" | "error"; busy: boolean; last?: D; fields?: FieldErrors | null };

/**
 * A preview command for the input being typed (the installment schedule, the split). `input`
 * is `null` while it can't be asked: the state goes back to `empty` at once. Only the answer
 * for the current input is shown; the previous one stays with `busy` until it arrives (R9,
 * #32, DEC-115).
 */
export function useLivePreview<I, D>(input: I | null, ask: ((input: I) => Promise<D>) | undefined): LivePreview<D> {
  const [state, setState] = useState<LivePreview<D>>({ status: "empty" });
  const key = input && ask ? JSON.stringify(input) : null;
  const asked = useRef<string | null>(null);
  const last = useRef<D | undefined>(undefined);

  useEffect(() => {
    asked.current = key;
    if (key === null || !ask) {
      last.current = undefined;
      setState({ status: "empty" });
      return;
    }
    setState((s) => (s.status === "empty" ? s : { ...s, busy: true }));
    const timer = setTimeout(() => {
      ask(JSON.parse(key) as I).then(
        (data) => {
          if (asked.current !== key) return;
          last.current = data;
          setState({ status: "ready", data, busy: false });
        },
        (raw: unknown) => {
          if (asked.current !== key) return;
          const { code, fields } = ApiError.from(raw);
          setState({
            status: code === "VALIDATION" ? "invalid" : code === "NOT_IMPLEMENTED" ? "notAvailable" : "error",
            busy: false,
            last: last.current,
            fields,
          });
        },
      );
    }, PREVIEW_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [key, ask]);

  return state;
}
