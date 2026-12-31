import { useLayoutEffect, useRef, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";

import { focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";

/**
 * "Reintentar". It goes away as it asks again; with `focusTitle`, the focus it had goes to the page's title
 * (MASTER §7.3 R11 d). Without it, what shows the button places focus itself.
 */
export function RetryButton({ focusTitle = false, onClick, ref, ...props }: ComponentProps<typeof Button> & { focusTitle?: boolean }) {
  const { t } = useTranslation();
  const own = useRef<HTMLButtonElement | null>(null);
  useLayoutEffect(() => {
    const button = own.current;
    if (!focusTitle) return;
    return () => {
      if (document.activeElement !== button) return;
      queueMicrotask(() => {
        if (document.activeElement === document.body) focusPageTitle();
      });
    };
  }, [focusTitle]);
  return (
    <Button
      type="button"
      variant="outline"
      {...props}
      ref={(node) => {
        own.current = node;
        if (typeof ref === "function") ref(node);
        else if (ref) ref.current = node;
      }}
      onClick={(e) => {
        // WebKit gives a pressed button no focus (as `LockedButton`).
        if (focusTitle && e.detail > 0) e.currentTarget.focus({ preventScroll: true });
        onClick?.(e);
      }}
    >
      {t("shell.retry")}
    </Button>
  );
}
