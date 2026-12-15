import type { TFunction } from "i18next";
import { HourglassIcon } from "lucide-react";
import { toast } from "sonner";

/**
 * MASTER §7.2 "Not yet available from an action outside a form": a default toast (never
 * `toast.error`, nothing is wrong) with the Hourglass icon.
 */
export function notAvailableToast(t: TFunction) {
  toast(t("states.notAvailableTitle"), {
    description: t("states.notAvailableBody"),
    icon: <HourglassIcon aria-hidden className="text-muted-foreground size-4" />,
  });
}
