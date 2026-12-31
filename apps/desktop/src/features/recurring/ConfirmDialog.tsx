import { useRef, useState } from "react";
import { ApiError } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { answerCopyKey } from "@/lib/api-errors";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

import { LockedButton } from "@/components/LockedButton";

export interface ConfirmDialogProps {
  title: string;
  body: string;
  cancelLabel: string;
  submitLabel: string;
  destructive?: boolean;
  /** Something else runs: confirming waits, and says why. */
  lock?: { locked: boolean; "aria-describedby"?: string };
  /** "alertdialog" when it interrupts what the user was doing with what they would lose. */
  role?: "alertdialog";
  onCancel: () => void;
  /**
   * Resolves when the caller has handled the answer (it closes the dialog); rejects with an
   * error the dialog shows as its form-level message.
   */
  onConfirm: () => Promise<void>;
  /** Radix calls it once the dialog has unmounted (focus has left with it): where focus rests. */
  onCloseAutoFocus?: (event: Event) => void;
}

/**
 * A small confirmation (Eliminar regla, Omitir): Cancelar has the default focus, and while the
 * write is in flight the dialog cannot close (MASTER §7.3 R4).
 */
export function ConfirmDialog({
  title,
  body,
  cancelLabel,
  submitLabel,
  destructive,
  lock,
  role,
  onCancel,
  onConfirm,
  onCloseAutoFocus,
}: ConfirmDialogProps) {
  const cancel = useRef<HTMLButtonElement>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ code: string; messageKey: string }>();
  const confirm = async () => {
    if (busy || lock?.locked) return;
    setBusy(true);
    setFailure(undefined);
    try {
      await onConfirm();
    } catch (raw) {
      setFailure({ code: ApiError.from(raw).code, messageKey: answerCopyKey(raw) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => open || busy || onCancel()}>
      <DialogContent
        {...(role && { role })}
        showCloseButton={false}
        onCloseAutoFocus={onCloseAutoFocus}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          cancel.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{body}</DialogDescription>
        </DialogHeader>
        <FormError code={failure?.code} messageKey={failure?.messageKey} />
        <DialogFooter>
          <LockedButton ref={cancel} type="button" variant="outline" locked={busy} onClick={onCancel}>
            {cancelLabel}
          </LockedButton>
          <LockedButton
            type="button"
            variant={destructive ? "destructive" : "default"}
            locked={busy || lock?.locked === true}
            aria-describedby={lock?.["aria-describedby"]}
            aria-busy={busy || undefined}
            onClick={() => void confirm()}
          >
            {submitLabel}
          </LockedButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
