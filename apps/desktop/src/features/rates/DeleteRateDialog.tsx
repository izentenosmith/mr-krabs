import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@mr-krabs/api-client";

import { FormError } from "@/components/form/FormError";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

export interface DeleteRateDialogProps {
  /** The rate's date as shown ("12 nov 2026"). */
  dateLabel: string;
  onOpenChange: (open: boolean) => void;
  /** Rejects with the core's error; NOT_FOUND is the page's to treat as success. */
  onConfirm: () => Promise<unknown>;
  onCloseAutoFocus: (e: Event) => void;
}

/** "¿Eliminar la tasa del {fecha}?" (rates.md Eliminar): no undo, so it is confirmed. */
export function DeleteRateDialog({ dateLabel, onOpenChange, onConfirm, onCloseAutoFocus }: DeleteRateDialogProps) {
  const { t } = useTranslation();
  const cancel = useRef<HTMLButtonElement>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | undefined>();
  const confirm = async () => {
    if (running) return;
    setRunning(true);
    setError(undefined);
    try {
      await onConfirm();
    } catch (raw) {
      setError(ApiError.from(raw).code);
      setRunning(false);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => running || onOpenChange(open)}>
      <DialogContent
        showCloseButton={false}
        className="sm:max-w-sm"
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          cancel.current?.focus(); // Cancelar is the default (rates.md)
        }}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <DialogHeader>
          <DialogTitle>{t("rates.deleteTitle", { date: dateLabel })}</DialogTitle>
          <DialogDescription>{t("rates.deleteBody")}</DialogDescription>
        </DialogHeader>
        <FormError code={error} />
        <DialogFooter>
          <Button
            ref={cancel}
            type="button"
            variant="outline"
            aria-disabled={running || undefined}
            onClick={() => running || onOpenChange(false)}
          >
            {t("rates.cancel")}
          </Button>
          <Button
            type="button"
            variant="destructive"
            aria-disabled={running || undefined}
            aria-busy={running || undefined}
            onClick={() => void confirm()}
          >
            {t("rates.delete")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
