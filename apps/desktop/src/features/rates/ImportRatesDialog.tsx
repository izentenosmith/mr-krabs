import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError, type FxImportResultDto } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { FormError } from "@/components/form/FormError";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";

const LINE_REASONS = ["date", "value", "nonPositive", "duplicateDate", "columns"] as const;
const FILE_REASONS = ["tooLarge", "tooManyRows", "encoding"] as const;
/**
 * File reasons with no copy of their own yet: they read as the form's VALIDATION copy until the
 * owner's wording lands (F69, Q-ui-fx-networth-5); then the reason moves to FILE_REASONS with its
 * `rates.fileError` string.
 */
const GENERIC_FILE_REASONS = ["unreadable"] as const;

type Rejection =
  | { kind: "line"; line: string; reason: (typeof LINE_REASONS)[number] }
  | { kind: "file"; reason: (typeof FILE_REASONS)[number] }
  | { kind: "code"; code: string };

/**
 * A rejected file (Q-ui-fx-networth-3): VALIDATION with `fields: { file: reasonKey, line? }`.
 * Anything else is the form-level copy of its code.
 */
function rejection(raw: unknown): Rejection {
  const error = ApiError.from(raw);
  const reason = error.fields?.file;
  const line = error.fields?.line;
  if (error.code === "VALIDATION" && reason) {
    if (line && (LINE_REASONS as readonly string[]).includes(reason))
      return { kind: "line", line, reason: reason as (typeof LINE_REASONS)[number] };
    if ((FILE_REASONS as readonly string[]).includes(reason))
      return { kind: "file", reason: reason as (typeof FILE_REASONS)[number] };
    if ((GENERIC_FILE_REASONS as readonly string[]).includes(reason)) return { kind: "code", code: "VALIDATION" };
  }
  return { kind: "code", code: error.code };
}

export interface ImportRatesDialogProps {
  currencyLabel: string;
  base: string;
  onOpenChange: (open: boolean) => void;
  /** The shell's file dialog: a path, or null when cancelled. */
  pickFile: () => Promise<string | null>;
  /** Rejects with the core's error; resolves with Rust's counts. */
  onImport: (path: string, overwrite: boolean) => Promise<FxImportResultDto>;
  onCloseAutoFocus: (e: Event) => void;
}

/** "Importar tasas {moneda} → {base}" (rates.md Importar CSV). The UI never reads the file. */
export function ImportRatesDialog({ currencyLabel, base, onOpenChange, pickFile, onImport, onCloseAutoFocus }: ImportRatesDialogProps) {
  const { t } = useTranslation();
  const overwriteId = useId();
  const choose = useRef<HTMLButtonElement>(null);
  const [overwrite, setOverwrite] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<Rejection | null>(null);

  const run = async () => {
    if (running) return; // one import at a time (R5)
    setRunning(true);
    try {
      const path = await pickFile();
      if (!path) return; // a cancelled picker does nothing
      setError(null);
      await onImport(path, overwrite);
    } catch (raw) {
      setError(rejection(raw));
      choose.current?.focus(); // the alert is read; the user can pick another file at once
    } finally {
      setRunning(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => running || onOpenChange(open)}>
      <DialogContent showCloseButton={false} onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle>{t("rates.importTitle", { currency: currencyLabel, base })}</DialogTitle>
          <DialogDescription>{t("rates.importBody")}</DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-3 text-sm">
          <p className="text-muted-foreground flex flex-wrap items-center gap-3">
            <span className="font-mono">05-11-2026;950,12</span>
            {t("rates.importOr")}
            <span className="font-mono">2026-11-05;950,12</span>
          </p>
          <p className="text-muted-foreground">{t("rates.importLimits")}</p>
          <label htmlFor={overwriteId} className="flex items-center gap-2">
            <input
              id={overwriteId}
              type="checkbox"
              checked={overwrite}
              onChange={(e) => setOverwrite(e.target.checked)}
              className="accent-primary size-4"
            />
            {t("rates.overwrite")}
          </label>
          {error?.kind === "line" && (
            <ErrorAlert>
              <p>{t("rates.lineError", { line: error.line, reason: t(`rates.reason.${error.reason}`) })}</p>
            </ErrorAlert>
          )}
          {error?.kind === "file" && (
            <ErrorAlert>
              <p>{t(`rates.fileError.${error.reason}`)}</p>
            </ErrorAlert>
          )}
          {error?.kind === "code" && <FormError code={error.code} />}
        </div>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={() => running || onOpenChange(false)} aria-disabled={running || undefined}>
            {t("rates.cancel")}
          </Button>
          <Button
            ref={choose}
            type="button"
            onClick={() => void run()}
            aria-disabled={running || undefined}
            aria-busy={running || undefined}
          >
            {running ? t("rates.importing") : t("rates.chooseFile")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
