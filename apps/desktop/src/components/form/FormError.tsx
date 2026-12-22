import { useTranslation } from "react-i18next";

import { ErrorAlert } from "@/components/ErrorAlert";
import { NotAvailable } from "@/components/NotAvailable";
import { errorCopyKey } from "@/lib/api-errors";

/**
 * Form-level server error, from `errors.root.server.type` (the error code). NOT_IMPLEMENTED
 * is the not-yet-available message, not an error (MASTER §7.2). `messageKey` is the answer's
 * own copy when it has one (`answerCopyKey`, or `errors.root.server.message`), else the code's.
 */
export function FormError({ code, messageKey }: { code?: string; messageKey?: string }) {
  const { t } = useTranslation();
  if (!code) return null;
  if (code === "NOT_IMPLEMENTED") return <NotAvailable />;
  return (
    <ErrorAlert>
      <p>{t((messageKey ?? errorCopyKey(code)) as "errors.code.INTERNAL")}</p>
    </ErrorAlert>
  );
}
