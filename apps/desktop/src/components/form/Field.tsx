import { useId, useState, type ReactElement } from "react";
import { CircleAlertIcon } from "lucide-react";
import { Slot } from "@radix-ui/react-slot";

/** Control classes for inputs and native selects (MASTER §7.1). */
export const controlClass =
  "border-input h-9 w-full rounded-md border bg-transparent px-3 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-focus-ring aria-invalid:border-destructive";

/** The id of a `Field`'s label, from its control's. */
export const fieldLabelId = (id: string) => `${id}-label`;

export interface FieldProps {
  label: string;
  /** Already translated message. */
  error?: string;
  /** Already translated help line under the control, read as its description. */
  hint?: string;
  /** The error shows elsewhere, as a `FieldError` with this id: the control still names it. */
  errorId?: string;
  /** Id of a help line shown elsewhere, read with the control too (one line under two fields). */
  describedBy?: string;
  /** The control; gets `id`, `aria-invalid` and `aria-describedby`. */
  children: ReactElement;
}

/** Label above the control, error line under it (MASTER §7.1). */
export function Field({ label, error, hint, describedBy: line, errorId: outside, children }: FieldProps) {
  const id = useId();
  const errorId = outside ?? `${id}-error`;
  const hintId = `${id}-hint`;
  const describedBy = [hint && hintId, line, error && errorId].filter(Boolean).join(" ") || undefined;
  return (
    <div data-field className="flex flex-col gap-1.5">
      <label id={fieldLabelId(id)} htmlFor={id} className="text-sm font-medium">
        {label}
      </label>
      <Slot id={id} aria-invalid={error ? true : undefined} aria-describedby={describedBy}>
        {children}
      </Slot>
      {hint && (
        <p id={hintId} className="text-muted-foreground text-xs">
          {hint}
        </p>
      )}
      {error && !outside && (
        // Keyed: another message is a new line, announced as such.
        <FieldError key={error} id={errorId} controlId={id}>
          {error}
        </FieldError>
      )}
    </div>
  );
}

/**
 * A field's error line (MASTER §7.1), for a control Field does not wrap (a radio group). When the
 * control, or anything in the group `controlId` names, has focus as its error appears, no focus
 * will come in to read it: the line is an alert.
 */
export function FieldError({ id, controlId, children }: { id: string; controlId?: string; children: string }) {
  const [isAlert] = useState(() => controlId !== undefined && !!document.getElementById(controlId)?.contains(document.activeElement));
  return (
    <p id={id} role={isAlert ? "alert" : undefined} className="text-destructive flex items-center gap-1 text-xs">
      <CircleAlertIcon className="size-3.5 shrink-0" aria-hidden />
      {children}
    </p>
  );
}
