import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import type { ExcludedDto } from "@mr-krabs/api-client";

/**
 * budget.md "Excluded currencies" (DEC-29 Q8): postings in other currencies are left out of
 * the totals and counted per currency. Information only, never a warning; nothing when empty.
 */
export function ExcludedNotice({ excluded, period }: { excluded: ExcludedDto[]; period: string }) {
  const { t } = useTranslation();
  if (excluded.length === 0) return null;
  const counts = excluded
    .map((e) => t("report.excluded.count", { count: e.count, currency: e.currency }))
    .join(" · ");
  return (
    <p className="text-muted-foreground flex items-start gap-1.5 text-xs">
      <Info aria-hidden className="mt-px size-3.5 shrink-0" />
      <span>{t("report.excluded.line", { counts, period })}</span>
    </p>
  );
}
