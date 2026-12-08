import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { DialogFooter } from "@/components/ui/dialog";

export interface FormDialogFooterProps {
  submitLabel: string;
  /** While true, neither button acts (ledger F39). */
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
      <Button ref={cancelRef} type="button" variant="outline" onClick={onCancel} disabled={submitting}>
        {t("categories.form.cancel")}
      </Button>
      <Button type="submit" variant={destructive ? "destructive" : "default"} disabled={submitting}>
        {submitLabel}
      </Button>
    </DialogFooter>
  );
}
