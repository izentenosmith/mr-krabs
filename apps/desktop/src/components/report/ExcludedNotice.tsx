import { useLayoutEffect, useRef } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";
import type { ConvertedDto, ExcludedDto } from "@mr-krabs/api-client";

import { focusPageTitle } from "@/components/PageTitle";
import { currencyLabel } from "@/lib/currency-label";

/** What a report DTO carries for its other-currency notes (DEC-100 Q3). */
export interface CurrencyNotes {
  excluded: ExcludedDto[];
  converted: ConvertedDto[];
  baseCurrency: string;
}

/**
 * budget.md "Other currencies: converted and no-rate notes" (shared): the no-rate line (M2's
 * wording, with "Agregar tasas") and the converted line. Information only, never a warning;
 * nothing when both lists are empty. `unit="accounts"` is Patrimonio's wording (net-worth.md),
 * which converts balances, not postings, and names no period.
 */
export function ExcludedNotice({
  report,
  period = "",
  unit = "entries",
}: {
  report: CurrencyNotes;
  period?: string;
  unit?: "entries" | "accounts";
}) {
  const { t } = useTranslation();
  const { excluded, converted, baseCurrency } = report;
  if (excluded.length === 0 && converted.length === 0) return null;
  const key = unit === "accounts" ? "report.accounts" : "report.excluded";
  const join = (items: { currency: string; count: number }[], part: "count" | "convertedCount") =>
    items.map((e) => t(`${key}.${part}`, { count: e.count, currency: currencyLabel(t, e.currency) })).join(" · ");
  return (
    <div className="flex flex-col gap-0.5">
      {excluded.length > 0 && (
        <p className="text-muted-foreground flex items-start gap-1.5 text-xs">
          <Info aria-hidden className="mt-px size-3.5 shrink-0" />
          <span>
            <span>{t(`${key}.line`, { counts: join(excluded, "count"), period })}</span>{" "}
            <AddRatesLink currency={excluded[0]!.currency} />
          </span>
        </p>
      )}
      {converted.length > 0 && (
        <p className="text-muted-foreground flex items-start gap-1.5 text-xs">
          <Info aria-hidden className="mt-px size-3.5 shrink-0" />
          <span>
            {t(`${key}.convertedLine`, { counts: join(converted, "convertedCount"), base: currencyLabel(t, baseCurrency), period })}
          </span>
        </p>
      )}
    </div>
  );
}

/**
 * "Agregar tasas" (budget.md): to Tasas de cambio with the currency chosen. When a refetch
 * removes the notice while the link has focus, focus goes to the page title (MASTER §7.3 R11 d)
 * instead of being lost with the link.
 */
function AddRatesLink({ currency }: { currency: string }) {
  const { t } = useTranslation();
  const ref = useRef<HTMLAnchorElement>(null);
  useLayoutEffect(() => {
    const link = ref.current;
    // Runs before the link leaves the DOM, so it can still tell whether it holds focus.
    return () => {
      if (link && document.activeElement === link) queueMicrotask(focusPageTitle);
    };
  }, []);
  return (
    <Link ref={ref} to="/rates" search={{ currency }} className="text-primary focus-visible:ring-focus-ring rounded-sm underline outline-none focus-visible:ring-[3px]">
      {t("report.addRates")}
    </Link>
  );
}
