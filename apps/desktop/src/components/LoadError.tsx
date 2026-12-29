import type { Ref } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { Button } from "@/components/ui/button";
import { errorCopyKey } from "@/lib/api-errors";

/** A failed load (MASTER §7.2): the code's copy (MASTER §7.1, never the raw code) and a retry. */
export function LoadError({
  error,
  onRetry,
  retryRef,
}: {
  error: unknown;
  onRetry: () => void;
  retryRef?: Ref<HTMLButtonElement>;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-3">
      <ErrorAlert>
        <p>{t(errorCopyKey(ApiError.from(error).code))}</p>
      </ErrorAlert>
      <Button ref={retryRef} type="button" variant="outline" onClick={onRetry}>
        {t("shell.retry")}
      </Button>
    </div>
  );
}
