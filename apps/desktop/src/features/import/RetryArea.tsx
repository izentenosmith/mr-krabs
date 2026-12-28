import { useEffect, useRef, type MouseEvent, type ReactNode, type RefObject } from "react";

import { focusPageTitle } from "@/components/PageTitle";

/** `LoadError`'s button. */
const RETRY = '[role="alert"] ~ button';

/**
 * Where a "Reintentar" shows. In a form it only asks again, it never submits. It unmounts while its
 * data loads, so once that ends focus goes to it if it failed again, else to the page's primary,
 * else to the title (MASTER §7.3 R11), unless the user moved on.
 */
export function RetryArea({
  isBusy,
  primary,
  children,
}: {
  isBusy: boolean;
  primary?: RefObject<HTMLButtonElement | null>;
  children: ReactNode;
}) {
  const area = useRef<HTMLDivElement>(null);
  const pressed = useRef<HTMLButtonElement | null>(null);
  const onClick = (e: MouseEvent) => {
    const button = (e.target as Element).closest<HTMLButtonElement>(RETRY);
    if (!button) return;
    e.preventDefault();
    pressed.current = button;
  };
  // After every render: what shows after the retry isn't known here.
  useEffect(() => {
    if (!pressed.current || pressed.current.isConnected || isBusy) return;
    pressed.current = null;
    if (document.activeElement !== document.body) return;
    const again = area.current?.querySelector<HTMLElement>(RETRY);
    if (again) again.focus();
    else if (primary?.current && primary.current.getAttribute("aria-disabled") !== "true") primary.current.focus();
    else focusPageTitle();
  });
  return (
    <div ref={area} onClick={onClick} className="contents">
      {children}
    </div>
  );
}
