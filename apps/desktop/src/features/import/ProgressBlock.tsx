/// <reference lib="es2023.intl" />
import { useId, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { ImportProgressDto } from "@mr-krabs/api-client";

import { focusPageTitle } from "@/components/PageTitle";
import { Card } from "@/components/ui/card";
import { LockedButton } from "@/features/recurring/LockedButton";

/** Counts, never money. `always`: Spanish leaves out the point of 8.200 by default. */
const useCount = () => {
  const { i18n } = useTranslation();
  const format = new Intl.NumberFormat(i18n.language, { useGrouping: "always" });
  return (n: number) => format.format(n);
};

/** pages/importar.md "Progress and cancelling": in place of the region that waits. Presentational. */
export function ProgressBlock({ progress, fileName, onCancel }: { progress: ImportProgressDto; fileName?: string; onCancel: () => void }) {
  const { t } = useTranslation();
  const count = useCount();
  const id = useId();
  const cancel = useRef<HTMLButtonElement>(null);
  const { step, done, total, cancellable } = progress;

  // Focus comes here only when the control that started it went away (R4), and never ends on the body.
  useLayoutEffect(() => {
    const button = cancel.current;
    const timer = setTimeout(() => document.activeElement === document.body && button?.focus(), 0);
    return () => {
      clearTimeout(timer);
      if (document.activeElement === button) setTimeout(() => document.activeElement === document.body && focusPageTitle(), 0);
    };
  }, []);

  const reason = cancellable ? undefined : t(step === "undoing" ? "import.step.cantCancelUndo" : "import.step.cantCancelSave");
  return (
    <Card className="gap-3 rounded-lg p-4 shadow-none">
      <p id={`${id}-step`} className="text-sm font-medium">
        {t(`import.step.${step}`)}
      </p>
      <div
        role="progressbar"
        aria-labelledby={`${id}-step`}
        aria-valuemin={0}
        {...(total !== null && { "aria-valuenow": done, "aria-valuemax": total })}
        className="bg-muted h-2 overflow-hidden rounded-full"
      >
        {total !== null && total > 0 && <div className="bg-primary h-full" style={{ width: `${Math.min(100, (100 * done) / total)}%` }} />}
      </div>
      <div className="flex items-center gap-3">
        <div className="text-muted-foreground min-w-0 flex-1 text-sm">
          {fileName && <p className="truncate">{fileName}</p>}
          {total !== null && <p className="tabular-nums">{t("import.step.count", { count: total, done: count(done), total: count(total) })}</p>}
          {reason && <p id={`${id}-reason`}>{reason}</p>}
        </div>
        <LockedButton ref={cancel} variant="outline" locked={!cancellable} aria-describedby={reason && `${id}-reason`} onClick={onCancel}>
          {t("import.cancel")}
        </LockedButton>
      </div>
    </Card>
  );
}

/** Says a change of step, and nothing else: always on the page, so it is heard when it changes. */
export function StepAnnouncer({ step }: { step?: ImportProgressDto["step"] }) {
  const { t } = useTranslation();
  return (
    <p role="status" className="sr-only">
      {step && t(`import.step.${step}`)}
    </p>
  );
}
