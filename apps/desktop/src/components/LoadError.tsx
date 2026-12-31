import type { Ref } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@mr-krabs/api-client";

import { ErrorAlert } from "@/components/ErrorAlert";
import { RetryButton } from "@/components/RetryButton";
import { errorCopyKey } from "@/lib/api-errors";

/** A failed load (MASTER §7.2): the code's copy (MASTER §7.1, never the raw code) and a retry. */
export function LoadError({
  error,
  onRetry,
  retryRef,
  focusTitle,
}: {
  error: unknown;
  onRetry: () => void;
  retryRef?: Ref<HTMLButtonElement>;
  /** Pressed, focus goes to the page's title (`RetryButton`), where the page doesn't place it itself. */
  focusTitle?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-start gap-3">
      <ErrorAlert>
        <p>{t(errorCopyKey(ApiError.from(error).code))}</p>
      </ErrorAlert>
      <RetryButton ref={retryRef} focusTitle={focusTitle} onClick={onRetry} />
    </div>
  );
}
