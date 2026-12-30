import { useEffect, useId, useRef, type KeyboardEvent } from "react";
import { CircleAlert } from "lucide-react";

import { MoneyInput } from "@/components/form/MoneyInput";
import { cn } from "@/lib/utils";

import type { CellEdit, CommitTrigger } from "./usePlannedEdit";

export interface PlannedCellProps {
  /** `planned.display`, or "" when its `minor` is 0 (blank cell). */
  display: string;
  /** Accessible name of the cell's button (pages/budget.md). */
  name: string;
  /** Accessible name of the input while editing. */
  inputLabel: string;
  currency: string;
  /** Groups: "Monto propio del grupo; …" under the input. */
  hint?: string;
  /** This cell's open edit, if any. */
  edit: CellEdit | null;
  /** Start an edit; `initial` is a typed digit that replaces the seed. */
  onStart(initial?: string): void;
  onChange(text: string): void;
  onCommit(trigger: CommitTrigger): void;
  onCancel(): void;
  /** The cell went away with an edit open (pages/budget.md: an edit never outlives its cell). */
  onDiscard(): void;
  /** Roving tabindex belongs to the grid: the button is not its own tab stop. */
  tabIndex?: number;
}

const DIGIT = /^[0-9]$/;

/**
 * A Planificado cell: a button showing the plan, which becomes a `MoneyInput` while
 * editing (Enter, a click, which is also VoiceOver's press, or a digit). The text goes to Rust as typed (rule 5).
 */
export function PlannedCell({
  display,
  name,
  inputLabel,
  currency,
  hint,
  edit,
  onStart,
  onChange,
  onCommit,
  onCancel,
  onDiscard,
  tabIndex = -1,
}: PlannedCellProps) {
  const input = useRef<HTMLInputElement>(null);
  const messages = useRef<HTMLDivElement>(null);
  const errorId = useId();
  const hintId = useId();
  const opened = edit !== null;
  const error = edit?.error ?? null;

  useEffect(() => {
    const el = input.current;
    if (!opened || !el) return;
    el.focus();
    if (edit?.selectAll) el.select();
    else el.setSelectionRange(el.value.length, el.value.length);
    // Only when the input opens: later renders must not move the caret.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [opened]);

  useEffect(() => {
    if (error) input.current?.focus(); // a blur commit's error takes focus back
  }, [error]);

  // A message the grid's edge would cut scrolls the grid just enough to show it whole (N-1014).
  useEffect(() => {
    const el = messages.current;
    const region = el?.closest<HTMLElement>("[data-treegrid-scroll]");
    if (!el || !region) return;
    // Where the region stops showing rows: above its border and any scrollbar.
    const edge = region.getBoundingClientRect().top + region.clientTop + region.clientHeight;
    const cut = el.getBoundingClientRect().bottom - edge;
    if (cut > 0) region.scrollTop += Math.ceil(cut);
  }, [opened, error]);

  // Unmounting with an edit open (year mode, a collapsed or scrolled-out row) is a blur: new
  // text is sent, and an edit with nothing left to send (unchanged, or rejected) ends.
  const onUnmount = useRef({ opened, onCommit, onDiscard });
  onUnmount.current = { opened, onCommit, onDiscard };
  useEffect(
    () => () => {
      const { opened: open, onCommit: commit, onDiscard: discard } = onUnmount.current;
      if (!open) return;
      commit("blur");
      discard(); // a no-op once the commit above is saving
    },
    [],
  );

  if (!edit) {
    const onKeyDown = (e: KeyboardEvent) => {
      // ⌘1–3 are the lens shortcuts, not a typed digit (as the grid's own cell keys).
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key !== "Enter" && !DIGIT.test(e.key)) return;
      e.preventDefault();
      e.stopPropagation();
      onStart(e.key === "Enter" ? undefined : e.key);
    };
    return (
      <button
        type="button"
        tabIndex={tabIndex}
        aria-label={name}
        onClick={() => onStart()}
        onKeyDown={onKeyDown}
        className="hover:bg-accent focus-visible:ring-focus-ring -mx-2 block h-8 w-[calc(100%+1rem)] rounded-md px-2 text-right tabular-nums outline-none focus-visible:ring-[3px] focus-visible:ring-inset"
      >
        {display}
      </button>
    );
  }

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    e.stopPropagation(); // while editing every key belongs to the input
    if (e.key === "Enter") {
      e.preventDefault();
      onCommit("enter");
    } else if (e.key === "Tab") {
      e.preventDefault();
      onCommit(e.shiftKey ? "shiftTab" : "tab");
    } else if (e.key === "Escape") {
      e.preventDefault();
      onCancel();
    }
  };

  return (
    // The amount stays underneath, unseen, so the column keeps the width it had; the input lies over
    // it, on the button's own box, and the messages float (pages/budget.md: 136px columns, 36px rows).
    <div className="relative h-8">
      <span aria-hidden className="invisible">
        {display}
      </span>
      <div className="absolute inset-y-0 -right-2 -left-2">
        <MoneyInput
          ref={input}
          currency={currency}
          aria-label={inputLabel}
          value={edit.text}
          readOnly={edit.saving}
          aria-busy={edit.saving || undefined}
          aria-invalid={error ? true : undefined}
          aria-describedby={[hint && hintId, error && errorId].filter(Boolean).join(" ") || undefined}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={onKeyDown}
          onBlur={() => onCommit("blur")}
          className={cn("h-8 pr-10 pl-2", error && "border-destructive")}
        />
        {(hint || error) && (
          // MASTER §7.2's cell popover: a group's hint first, the error below it (N-1013).
          <div
            ref={messages}
            className="bg-popover absolute top-full left-0 z-40 mt-1 flex w-max flex-col gap-1 rounded-md border px-2 py-1 text-left text-xs font-normal shadow-md"
          >
            {hint && (
              <p id={hintId} className="text-muted-foreground">
                {hint}
              </p>
            )}
            {error && (
              <div
                id={errorId}
                role={error.announce ? "alert" : undefined}
                className="text-destructive flex items-center gap-1"
              >
                <CircleAlert aria-hidden className="size-3 shrink-0" />
                {error.message}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
