import { ArrowLeftRight, CalendarClock, CreditCard, HandCoins, Receipt, RefreshCw, type LucideIcon } from "lucide-react";
import type { RecurringKind } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

/** Kind icons (pages/recurring.md "Kind", pages/dashboard.md "Próximos"). */
export const kindIcon: Record<RecurringKind | "card" | "installment", LucideIcon> = {
  bill: Receipt,
  subscription: RefreshCw,
  income: HandCoins,
  transfer: ArrowLeftRight,
  card: CreditCard,
  installment: CalendarClock,
};

/** Icon (`muted-foreground`) + label (`foreground`), `text-sm` by default. */
export function KindLabel({
  kind,
  label,
  className,
}: {
  kind: keyof typeof kindIcon;
  label: string;
  className?: string;
}) {
  const Icon = kindIcon[kind];
  return (
    <span className={cn("inline-flex items-center gap-1", className)}>
      <Icon aria-hidden className="text-muted-foreground size-3.5 shrink-0" />
      <span>{label}</span>
    </span>
  );
}
