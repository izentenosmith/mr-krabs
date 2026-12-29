import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, ApiError, type ImportBatchDto, type ImportFilter } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { LockedButton } from "@/features/recurring/LockedButton";
import { cn } from "@/lib/utils";

import { useRunningImport } from "./ImportProvider";
import { refusalKey } from "./refusal";
import { DIALOG, DIALOG_TITLE } from "./review/dialogStyle";

/** "Volver a leer el archivo": no copy of it is kept, so its columns can't be matched again without it. */
export function ReadAgainDialog({ batch, filter, onClose, focusOpener }: { batch: ImportBatchDto; filter?: ImportFilter; onClose: () => void; focusOpener: () => void }) {
  const { t } = useTranslation();
  const { detectAgain, match, progress, cancel } = useRunningImport();
  const [isReading, setReading] = useState(false);
  const [refusal, setRefusal] = useState<string>();
  const button = useRef<HTMLButtonElement>(null);
  const choose = async () => {
    if (isReading) return;
    setReading(true);
    setRefusal(undefined);
    try {
      const path = await api.dialog.openFile({ filters: [{ name: t("import.fileFilter"), extensions: ["csv", "txt", "xlsx", "xls"] }] });
      const found = path ? await detectAgain(batch, path) : null;
      if (path && found?.openBatchId === batch.id) match({ path, found, replaces: { ...batch, filter } });
      else if (found) setRefusal(t("import.readAgain.otherFile"));
    } catch (raw) {
      if (ApiError.from(raw).code === "IMPORT_CANCELLED") return onClose();
      setRefusal(t(refusalKey(raw)));
    } finally {
      setReading(false);
      button.current?.focus();
    }
  };
  // The block with the import's own "Cancelar" is behind this dialog.
  const canCancel = !isReading || progress?.cancellable === true;
  const leave = () => {
    if (!isReading) onClose();
    else if (canCancel) cancel();
  };
  return (
    <Dialog open onOpenChange={(open) => open || leave()}>
      <DialogContent
        showCloseButton={false}
        className={cn(DIALOG, "sm:max-w-md")}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          button.current?.focus();
        }}
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          focusOpener();
        }}
      >
        <DialogHeader>
          <DialogTitle className={DIALOG_TITLE}>{t("import.readAgain.title")}</DialogTitle>
          <DialogDescription>{t("import.readAgain.body")}</DialogDescription>
        </DialogHeader>
        {refusal && <ErrorAlert>{refusal}</ErrorAlert>}
        <DialogFooter>
          <LockedButton type="button" variant="outline" locked={!canCancel} onClick={leave}>
            {t("import.cancel")}
          </LockedButton>
          <LockedButton ref={button} type="button" locked={isReading} aria-busy={isReading || undefined} onClick={() => void choose()}>
            {t("import.choose")}
          </LockedButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
