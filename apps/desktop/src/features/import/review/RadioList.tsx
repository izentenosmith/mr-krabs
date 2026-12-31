import { useId, type ReactNode } from "react";

import { FieldError } from "@/components/form/Field";
import { cn } from "@/lib/utils";

export const Hint = ({ children }: { children: string }) => <p className="text-muted-foreground text-xs">{children}</p>;

/** Radios under one label, with the refusal of what was chosen. */
export function Group({ label, isLabelShown, error, isScrolled, children }: { label: string; isLabelShown?: boolean; error?: string; isScrolled?: boolean; children: ReactNode }) {
  const id = useId();
  return (
    <div className="flex flex-col gap-2">
      <p id={id} className={isLabelShown ? "text-sm font-medium" : "sr-only"}>
        {label}
      </p>
      <div
        id={`${id}-group`}
        role="radiogroup"
        aria-labelledby={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={error && `${id}-error`}
        // More than five candidates scroll inside their list, with part of the sixth in sight. Its padding is for the focus ring.
        className={cn("flex flex-col gap-2", isScrolled && "-mx-1 -mt-1 max-h-40 overflow-y-auto p-1")}
      >
        {children}
      </div>
      {error && <FieldError key={error} id={`${id}-error`} controlId={`${id}-group`}>{error}</FieldError>}
    </div>
  );
}

/** One radio; with a `reason` it can be reached and read, not chosen. */
export function Option({
  group,
  isAnswer,
  isChosen,
  reason,
  extra,
  amount,
  onChoose,
  children,
}: {
  group: string;
  isAnswer?: boolean;
  isChosen: boolean;
  reason?: string;
  extra?: ReactNode;
  /** After its name, in one piece: a line may break after the minus sign. */
  amount?: string;
  onChoose: () => void;
  children: string;
}) {
  const id = useId();
  return (
    <div className="shrink-0 text-sm">
      <label className={cn("flex items-start gap-2", reason && "text-muted-foreground")}>
        <input
          type="radio"
          name={group}
          checked={isChosen}
          onChange={() => !reason && onChoose()}
          data-answer={isAnswer ? "" : undefined}
          aria-disabled={reason ? true : undefined}
          aria-describedby={reason && id}
          className="accent-primary mt-1 shrink-0"
        />
        <span className="min-w-0 flex-1 break-words">
          {children}
          {amount && (
            <>
              {" · "}
              <span className="whitespace-nowrap">{amount}</span>
            </>
          )}
        </span>
        {extra}
      </label>
      {reason && (
        <p id={id} className="text-muted-foreground pl-6 text-xs">
          {reason}
        </p>
      )}
    </div>
  );
}
