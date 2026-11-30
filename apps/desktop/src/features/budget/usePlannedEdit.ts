import { useCallback, useRef, useState } from "react";

/** What the page's `budget_set` call came back with, already sorted by how the cell reacts. */
export type CommitResult =
  | { status: "saved" }
  | { status: "invalid"; message: string } // VALIDATION: stay open with the message
  | { status: "failed" }; // anything else: back to the old value (the page toasts)

export type CommitTrigger = "enter" | "tab" | "shiftTab" | "blur";
/** Why an edit closed, so the page knows where focus goes (pages/budget.md "Saving"). */
export type CloseReason = CommitTrigger | "cancel" | "failed";

/** The open edit as one cell sees it. */
export interface CellEdit {
  text: string;
  /** Select the seed on open; false when a typed digit replaced it. */
  selectAll: boolean;
  saving: boolean;
  /** `announce`: focus never left the input (not a blur commit), so the popover is an alert. */
  error: { message: string; announce: boolean } | null;
}

interface OpenEdit extends CellEdit {
  key: string;
  seed: string;
  /** The text the error is about: committing it again sends nothing. */
  rejected: string | null;
}

/**
 * At most one Planificado edit at a time (pages/budget.md "Planificado cells"). It holds the
 * typed text, sends it as typed through `commit`, and tells the page how the edit closed;
 * the page owns the Rust call, the toasts and where focus goes next.
 */
export function usePlannedEdit(options: {
  commit(key: string, text: string): Promise<CommitResult>;
  onClosed(key: string, why: CloseReason): void;
}) {
  // The latest callbacks, so the handlers below stay stable (pages memoize their columns).
  const latest = useRef(options);
  latest.current = options;
  const [open, setOpenState] = useState<OpenEdit | null>(null);
  // The latest edit for event handlers that run before React re-renders (blur after Enter).
  const current = useRef<OpenEdit | null>(null);
  const setOpen = useCallback((next: OpenEdit | null) => {
    current.current = next;
    setOpenState(next);
  }, []);

  const close = useCallback(
    (key: string, why: CloseReason) => {
      setOpen(null);
      latest.current.onClosed(key, why);
    },
    [setOpen],
  );

  const start = useCallback(
    (key: string, seed: string, initial?: string) => {
    if (current.current) return; // one edit at a time, and none while one is saving
    setOpen({
      key,
      seed,
      text: initial ?? seed,
      selectAll: initial === undefined,
      saving: false,
      error: null,
      rejected: null,
    });
    },
    [setOpen],
  );

  const change = useCallback(
    (text: string) => {
      const edit = current.current;
      if (!edit || edit.saving) return;
      setOpen({ ...edit, text, error: null, rejected: null });
    },
    [setOpen],
  );

  const cancel = useCallback(() => {
    const edit = current.current;
    if (edit && !edit.saving) close(edit.key, "cancel");
  }, [close]);

  /**
   * Drops an open edit without sending it or moving focus: its cell is gone (another month,
   * year mode, a collapsed or scrolled-out row). A save already sent finishes on its own.
   */
  const discard = useCallback(() => {
    if (current.current && !current.current.saving) setOpen(null);
  }, [setOpen]);

  const send = useCallback(async (trigger: CommitTrigger) => {
    const edit = current.current;
    if (!edit || edit.saving) return;
    if (edit.rejected !== null && edit.text === edit.rejected) return; // same text again
    if (edit.text === edit.seed) return close(edit.key, trigger); // nothing to send
    setOpen({ ...edit, saving: true });
    const result = await latest.current.commit(edit.key, edit.text);
    if (result.status === "saved") return close(edit.key, trigger);
    if (result.status === "failed") return close(edit.key, "failed");
    setOpen({
      ...edit,
      saving: false,
      error: { message: result.message, announce: trigger !== "blur" },
      rejected: edit.text,
    });
  }, [close, setOpen]);

  const commit = useCallback((trigger: CommitTrigger) => void send(trigger), [send]);
  const editFor = useCallback((key: string): CellEdit | null => (open?.key === key ? open : null), [open]);

  return {
    /** An edit is open (the grid suspends its keys meanwhile). */
    editing: open !== null,
    /** Changes whenever the open edit does: a memo dependency for cells that render it. */
    editFor,
    start,
    change,
    commit,
    cancel,
    discard,
  };
}
