import { useId, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";

import { currencyLabel } from "@/lib/currency-label";
import { cn } from "@/lib/utils";

import { controlClass } from "./Field";

/**
 * Amount as text, sent to Rust as typed (CLAUDE.md rule 5): no parsing or formatting here.
 * The currency code is a muted suffix, read with the field (MASTER §7.1).
 */
export function MoneyInput({
  currency,
  className,
  "aria-describedby": describedBy,
  ...props
}: ComponentProps<"input"> & { currency: string }) {
  const { t } = useTranslation();
  const currencyId = useId();
  return (
    <div className="relative">
      <input
        type="text"
        inputMode="decimal"
        autoComplete="off"
        className={cn(controlClass, "pr-14 text-right tabular-nums", className)}
        aria-describedby={[currency && currencyId, describedBy].filter(Boolean).join(" ") || undefined}
        {...props}
      />
      <span
        id={currencyId}
        aria-hidden
        className="text-muted-foreground pointer-events-none absolute inset-y-0 right-3 flex items-center text-xs"
      >
        {currencyLabel(t, currency)}
      </span>
    </div>
  );
}
