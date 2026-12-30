import { forwardRef, useEffect, useImperativeHandle, useRef, type ReactNode } from "react";

/** The page title's marker: the one element R11 d and R13 send focus to. */
const TITLE_ATTR = "data-page-title";

/** MASTER §7.3 R11 d: focus the shown page's title (no ring, M2/DEC-66). */
export function focusPageTitle() {
  document.querySelector<HTMLElement>(`[${TITLE_ATTR}]`)?.focus();
}

/**
 * A page's `h1` (MASTER §5.4), its only one: focusable by script only, without a ring (M2/DEC-66). With
 * `takeLostFocus`, it takes focus on mount when nothing holds it — a link inside the content
 * navigated here and unmounted itself (R13); a sidebar link keeps its focus.
 */
export const PageTitle = forwardRef<HTMLHeadingElement, { children: ReactNode; takeLostFocus?: boolean }>(
  function PageTitle({ children, takeLostFocus = false }, forwarded) {
    const ref = useRef<HTMLHeadingElement>(null);
    useImperativeHandle(forwarded, () => ref.current!);
    useEffect(() => {
      if (!takeLostFocus) return;
      const active = document.activeElement;
      if (!active || active === document.body) ref.current?.focus();
    }, [takeLostFocus]);
    return (
      <h1 ref={ref} {...{ [TITLE_ATTR]: "" }} tabIndex={-1} className="text-xl font-semibold focus-visible:outline-hidden">
        {children}
      </h1>
    );
  },
);
