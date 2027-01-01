import { forwardRef, useEffect, useImperativeHandle, useRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useIsPageCovered } from "@/lib/cover";
import { cn } from "@/lib/utils";

/** The page title's marker: the one element R11 d and R13 send focus to. */
const TITLE_ATTR = "data-page-title";

/** MASTER §7.3 R11 d: focus the shown page's title (no ring, M2/DEC-66). */
export function focusPageTitle(options?: FocusOptions) {
  document.querySelector<HTMLElement>(`[${TITLE_ATTR}]`)?.focus(options);
}

/**
 * A page's `h1` (MASTER §5.4), its only one: focusable by script only, without a ring (M2/DEC-66). With
 * `takeLostFocus`, it takes focus on mount when nothing holds it — a link inside the content
 * navigated here and unmounted itself (R13); a sidebar link keeps its focus. While it is shown, the
 * document's title names the page with the same words (§5.4), except behind the lock screen.
 */
export const PageTitle = forwardRef<HTMLHeadingElement, { children: ReactNode; takeLostFocus?: boolean; className?: string }>(
  function PageTitle({ children, takeLostFocus = false, className }, forwarded) {
    const { t } = useTranslation();
    const ref = useRef<HTMLHeadingElement>(null);
    const isCovered = useIsPageCovered();
    useImperativeHandle(forwarded, () => ref.current!);
    useEffect(() => {
      if (!takeLostFocus) return;
      const active = document.activeElement;
      if (!active || active === document.body) ref.current?.focus();
    }, [takeLostFocus]);
    useEffect(() => {
      document.title = isCovered ? t("shell.brand") : `${ref.current?.textContent} · ${t("shell.brand")}`;
    }, [t, children, isCovered]);
    useEffect(() => () => void (document.title = t("shell.brand")), [t]);
    return (
      <h1 ref={ref} {...{ [TITLE_ATTR]: "" }} tabIndex={-1} className={cn("text-xl font-semibold focus-visible:outline-hidden", className)}>
        {children}
      </h1>
    );
  },
);
