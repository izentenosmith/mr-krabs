import { useLayoutEffect, useRef, type ComponentProps, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";

/**
 * "Reintentar". It goes away as it asks again; with `focusTitle`, the focus it had goes to the page's title
 * (MASTER §7.3 R11 d); with `focusNext`, to that control. With neither, what shows the button places focus itself.
 */
export function RetryButton({
  focusTitle = false,
  focusNext,
  onClick,
  ref,
  ...props
}: ComponentProps<typeof Button> & { focusTitle?: boolean; focusNext?: RefObject<HTMLElement | null> }) {
  const { t } = useTranslation();
  const own = useRef<HTMLButtonElement | null>(null);
  useLayoutEffect(() => {
    const button = own.current;
    if (!focusTitle && !focusNext) return;
    const next = () => focusNext?.current;
    return () => {
      if (document.activeElement !== button) return;
      queueMicrotask(() => {
        // Lost, or already taken by the dialog around it (Radix's focus trap).
        const active = document.activeElement;
        if (active !== document.body && !active?.contains(next() ?? null)) return;
        // The page doesn't move: what was asked again stays in view.
        if (focusTitle) focusPageTitle({ preventScroll: true });
        else next()?.focus();
      });
    };
  }, [focusTitle, focusNext]);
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
        if (e.detail > 0) e.currentTarget.focus({ preventScroll: true });
        onClick?.(e);
      }}
    >
      {t("shell.retry")}
    </Button>
  );
}
