import type { UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { isNotImplemented } from "@/lib/api-errors";

/** What a control waits for, until its data is here (MASTER §7.2); `id` names it as that control's reason. */
export function QueryNote({ query, id }: { query: UseQueryResult; id: string }) {
  const { t } = useTranslation();
  if (query.data !== undefined) return null;
  return (
    <div id={id}>
      {!query.isError ? (
        <p className="text-muted-foreground text-xs">{t("shell.loading")}</p>
      ) : isNotImplemented(query.error) ? (
        <NotAvailable />
      ) : (
        <LoadError error={query.error} onRetry={() => void query.refetch()} />
      )}
    </div>
  );
}
