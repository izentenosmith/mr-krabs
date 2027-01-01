import type { Ref } from "react";
import { useTranslation } from "react-i18next";

import { ErrorAlert } from "@/components/ErrorAlert";
import { Button } from "@/components/ui/button";
import { errorCopyKey } from "@/lib/api-errors";

import { StatusScreen } from "./StatusScreen";

/** The app couldn't start: why, and "Reintentar". */
export function StartError({ code, onRetry, buttonRef }: { code: string; onRetry: () => void; buttonRef?: Ref<HTMLButtonElement> }) {
  const { t } = useTranslation();
  return (
    <StatusScreen>
      <ErrorAlert>
        <h1 className="font-medium">{t("shell.bootstrapError")}</h1>
        <p>{t(errorCopyKey(code))}</p>
      </ErrorAlert>
      <Button ref={buttonRef} variant="outline" size="sm" className="mt-4" onClick={onRetry}>
        {t("shell.retry")}
      </Button>
    </StatusScreen>
  );
}
