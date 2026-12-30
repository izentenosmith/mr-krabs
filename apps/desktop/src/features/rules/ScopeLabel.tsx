import { useTranslation } from "react-i18next";
import { House, Laptop } from "lucide-react";
import type { ShareScope } from "@mr-krabs/api-client";

import { cn } from "@/lib/utils";

/** "Hogar" (its own colour, MASTER §2) or "Solo en este Mac", with its icon. */
export function ScopeLabel({ scope, className }: { scope: ShareScope; className?: string }) {
  const { t } = useTranslation();
  const Icon = scope === "household" ? House : Laptop;
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 text-xs whitespace-nowrap",
        scope === "household" ? "text-scope-household" : "text-muted-foreground",
        className,
      )}
    >
      <Icon aria-hidden className="size-3.5 shrink-0" />
      <span>{t(scope === "household" ? "rules.household" : "rules.device")}</span>
    </span>
  );
}
