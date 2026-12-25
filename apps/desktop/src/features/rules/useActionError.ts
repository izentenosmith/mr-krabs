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
