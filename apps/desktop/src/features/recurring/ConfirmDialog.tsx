import { useRef, useState } from "react";
import { ApiError } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

import { lockedClass } from "./locked";

export interface ConfirmDialogProps {
  title: string;
  body: string;
  cancelLabel: string;
  submitLabel: string;
  destructive?: boolean;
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
  onCancel,
  onConfirm,
  onCloseAutoFocus,
}: ConfirmDialogProps) {
  const cancel = useRef<HTMLButtonElement>(null);
  const [busy, setBusy] = useState(false);
  const [code, setCode] = useState<string>();
  const confirm = async () => {
    if (busy) return;
    setBusy(true);
    setCode(undefined);
    try {
      await onConfirm();
    } catch (raw) {
      setCode(ApiError.from(raw).code);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => open || busy || onCancel()}>
      <DialogContent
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
        <FormError code={code} />
        <DialogFooter>
          <Button
            ref={cancel}
            type="button"
            variant="outline"
            className={lockedClass}
            aria-disabled={busy || undefined}
            onClick={() => busy || onCancel()}
          >
            {cancelLabel}
          </Button>
          <Button
            type="button"
            variant={destructive ? "destructive" : "default"}
            className={lockedClass}
            aria-disabled={busy || undefined}
            aria-busy={busy || undefined}
            onClick={() => void confirm()}
          >
            {submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
