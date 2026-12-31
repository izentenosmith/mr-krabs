import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { UseQueryResult } from "@tanstack/react-query";

import { LoadError } from "@/components/LoadError";
import { NotAvailable } from "@/components/NotAvailable";
import { Card } from "@/components/ui/card";
import { isNotImplemented } from "@/lib/api-errors";

/**
 * A section's card with its loading, not-available and error states (MASTER §7.2); data stays through a refetch.
 * `focusTitle` as in `LoadError`: Importar's lists place the focus of a retry themselves.
 */
export function SectionCard({
  queries,
  focusTitle,
  children,
}: {
  queries: UseQueryResult[];
  focusTitle?: boolean;
  children: () => ReactNode;
}) {
  const { t } = useTranslation();
  const failed = queries.filter((q) => q.isError && q.data === undefined);
  const pending = failed.length === 0 && queries.some((q) => q.data === undefined);
  return (
    <Card className="gap-0 rounded-lg p-1 shadow-none" aria-busy={pending || undefined}>
      {failed.some((q) => isNotImplemented(q.error)) ? (
        <NotAvailable className="justify-center p-8" />
      ) : failed[0] ? (
        <div className="p-3">
          <LoadError focusTitle={focusTitle} error={failed[0].error} onRetry={() => failed.forEach((q) => void q.refetch())} />
        </div>
      ) : pending ? (
        <p className="text-muted-foreground p-3 text-sm">{t("shell.loading")}</p>
      ) : (
        children()
      )}
    </Card>
  );
}

/** An empty section that has no action of its own: one line (pages/reglas.md). */
export function EmptyLine({ children }: { children: string }) {
  return <p className="text-muted-foreground p-3 text-sm">{children}</p>;
}
