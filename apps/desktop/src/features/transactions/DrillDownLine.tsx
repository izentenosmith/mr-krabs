import { useTranslation } from "react-i18next";
import { Filter } from "lucide-react";

import { Button } from "@/components/ui/button";

export interface DrillDownLineProps {
  /** The category's name, or the "no longer exists" / "a category" copy; omitted when the link has none. */
  category?: string;
  /** The period in words ("noviembre 2026"); omitted when the link has none. */
  period?: string;
  /** The member's name (the member filter, DEC-201 Q6); omitted when none is chosen. */
  member?: string;
  onClear: () => void;
}

/**
 * pages/transactions.md "The filter line" (DEC-61): what a report drill-down filters by, and
 * "Quitar filtro". Plain information above the table: no warning tone, no live region.
 */
export function DrillDownLine({ category, period, member, onClear }: DrillDownLineProps) {
  const { t } = useTranslation();
  const drill =
    category && period ? t("tx.filteredBoth", { category, period }) : t("tx.filteredOne", { what: category ?? period });
  // The member joins the other parts with " · " (pages/transactions.md "Member filter").
  const text =
    member === undefined
      ? drill
      : category || period
        ? t("tx.member.joined", { filter: drill, member })
        : t("tx.filteredOne", { what: member });
  return (
    <div className="flex h-8 items-center gap-2 text-sm">
      <Filter aria-hidden className="text-muted-foreground size-3.5" />
      <p className="text-muted-foreground">{text}</p>
      <Button variant="ghost" size="sm" onClick={onClear}>
        {t("tx.clearFilter")}
      </Button>
    </div>
  );
}
