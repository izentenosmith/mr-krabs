import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import { notAvailableToast } from "@/components/report/notAvailableToast";
import { answerCopyKey, fieldMessage, isNotImplemented } from "@/lib/api-errors";

/** An action outside a form failed (MASTER §7.2): the not-available toast, else its error copy. */
export function useActionError() {
  const { t } = useTranslation();
  return (raw: unknown) => {
    if (isNotImplemented(raw)) notAvailableToast(t);
    else toast.error(t(answerCopyKey(raw)));
  };
}

/** Whether the component is still on screen when an answer arrives (MASTER §7.3 R7). */
export function useIsShown() {
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => void (shown.current = false);
  }, []);
  return shown;
}

/** Runs a dialog's write: refused once the dialog is gone, a toast says why, by its field if any (MASTER §7.3 R7). */
export function useDialogWrite(messageOf: (t: TFunction, path: string, key: string) => string | undefined = (t, _, key) => fieldMessage(t, key)) {
  const shown = useIsShown();
  const { t } = useTranslation();
  const actionError = useActionError();
  return async <T,>(write: () => Promise<T>) => {
    try {
      return await write();
    } catch (raw) {
      if (!shown.current) {
        const error = ApiError.from(raw);
        const field = error.code === "VALIDATION" ? Object.entries(error.fields ?? {}).find((f): f is [string, string] => !!f[1]) : undefined;
        if (field) toast.error(messageOf(t, ...field));
        else actionError(raw);
      }
      throw raw;
    }
  };
}
