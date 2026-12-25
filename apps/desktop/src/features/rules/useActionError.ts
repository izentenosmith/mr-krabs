import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";

import { notAvailableToast } from "@/components/report/notAvailableToast";
import { answerCopyKey, isNotImplemented } from "@/lib/api-errors";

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

/** Runs a dialog's write: refused once the dialog is gone, it says so in a toast (MASTER §7.3 R7). */
export function useDialogWrite() {
  const shown = useIsShown();
  const actionError = useActionError();
  return async <T,>(write: () => Promise<T>) => {
    try {
      return await write();
    } catch (raw) {
      if (!shown.current) actionError(raw);
      throw raw;
    }
  };
}
