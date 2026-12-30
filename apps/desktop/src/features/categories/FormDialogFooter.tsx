import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { LockedButton } from "@/components/LockedButton";
import { DialogFooter } from "@/components/ui/dialog";

export interface FormDialogFooterProps {
  submitLabel: string;
  /** While true, both buttons keep focus and neither acts (ledger F39, MASTER §7.3 R4). */
  submitting: boolean;
  onCancel: () => void;
  destructive?: boolean;
  cancelRef?: Ref<HTMLButtonElement>;
}

/** Cancelar + submit, the footer of every category dialog (pages/categories.md). */
export function FormDialogFooter({ submitLabel, submitting, onCancel, destructive, cancelRef }: FormDialogFooterProps) {
  const { t } = useTranslation();
  return (
    <DialogFooter>
      <LockedButton ref={cancelRef} type="button" variant="outline" locked={submitting} onClick={onCancel}>
        {t("categories.form.cancel")}
      </LockedButton>
      <LockedButton
        type="submit"
        variant={destructive ? "destructive" : "default"}
        locked={submitting}
        aria-busy={submitting || undefined}
      >
        {submitLabel}
      </LockedButton>
    </DialogFooter>
  );
}
