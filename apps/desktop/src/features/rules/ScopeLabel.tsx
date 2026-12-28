import { useTranslation } from "react-i18next";
import { House, Laptop } from "lucide-react";
import type { ShareScope } from "@mr-krabs/api-client";

/** "Hogar" or "Solo en este Mac", with its icon. */
export function ScopeLabel({ scope }: { scope: ShareScope }) {
  const { t } = useTranslation();
  const Icon = scope === "household" ? House : Laptop;
  return (
    <span className="text-muted-foreground inline-flex items-center gap-1 text-xs whitespace-nowrap">
      <Icon aria-hidden className="size-3.5 shrink-0" />
      <span>{t(scope === "household" ? "rules.household" : "rules.device")}</span>
    </span>
  );
}
