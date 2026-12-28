import { EyeOff } from "lucide-react";
import { useTranslation } from "react-i18next";

import { CUT_ROW, CutText } from "@/components/CutText";

/**
 * Stands where an account's name would (MASTER §5.5, M7/DEC-713): whose account it is, never
 * which one. `name` is its member's, `undefined` until the members load. Outside a list's row
 * nothing else takes focus for it, so it is its own tab stop (`isTabStop`, §5.1 hints).
 */
export function HiddenAccount({ name, label, isTabStop = false }: { name: string | undefined; label?: string; isTabStop?: boolean }) {
  const { t } = useTranslation();
  return (
    <span
      {...(isTabStop ? { ...CUT_ROW, tabIndex: 0 } : {})}
      className="text-muted-foreground focus-visible:ring-ring/50 flex min-w-0 items-center gap-1 rounded-sm outline-none focus-visible:ring-[3px]"
    >
      <EyeOff aria-hidden="true" className="size-3.5 shrink-0" />
      <CutText label={label} explanation={name && t("tx.hidden.hint", { name })}>
        {name ? t("tx.hidden.account", { name }) : t("tx.hidden.accountUnnamed")}
      </CutText>
    </span>
  );
}
